//! Git 运行环境的探测与自动安装。
//!
//! 应用只把 git 当外部工具用（同步与应用内升级都靠它），以前检测不到就只给一句
//! 提示，用户得自己去官网找安装包。这里改成：检测不到时给出「安装」按钮，
//! mac 走 Homebrew、Windows 走 winget，装完立刻复验并接着用。
//!
//! 抄自 nex_shift 的 `runtime.rs`，那条路已经被真机踩过一遍，最值钱的是这两条：
//! - 包管理器有一堆「不是失败」的非零退出码（已安装、已是最新）。只看
//!   `ExitStatus::success()` 会把「机器上本来就有」报成安装失败，
//!   于是用户反复点按钮，越点越像坏了。
//! - 装完必须重新解析路径。安装器把新目录写进 PATH/注册表，正在跑的进程拿到的是
//!   启动时那份环境变量，不复读就会「装成功了却说找不到」。

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// 装完之后给一次宽限：安装器收尾时才写注册表，立刻读可能还是旧值
const RETRY_AFTER_INSTALL: Duration = Duration::from_secs(2);
/// 一次 brew install 的天花板。brew 可能要现拉 bottles，几分钟到十几分钟都可能
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const BREW_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// winget 不回答就别再干等：它会停在一个永远没人回答的确认上
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const WINGET_TIMEOUT: Duration = Duration::from_secs(8 * 60);
/// 提权那次要更久，计时里包含用户读 UAC 对话框的时间
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const WINGET_ELEVATED_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// 交给界面的全部信息：能不能用、用的哪一个、缺的时候该走哪个包管理器。
/// 直接报出 git 的真实路径，是因为「到底用的是哪一个」是排查同步问题时第一个要问的事
/// （Apple 自带、Homebrew、Git for Windows 的行为确有差异）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub available: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// 缺失时可用的安装通道："homebrew" | "winget" | "" （没有通道的平台）
    pub installer: &'static str,
}

/// 缺失时用的安装通道。Linux 上没有对应通道，界面据此不显示按钮
pub fn installer_channel() -> &'static str {
    if cfg!(target_os = "macos") {
        "homebrew"
    } else if cfg!(target_os = "windows") {
        "winget"
    } else {
        ""
    }
}

/// 从 `git version 2.50.1 (Apple Git-155)` 里取出 `2.50.1`
fn version_of(output: &str) -> Option<String> {
    let mut it = output.trim().split_whitespace();
    if it.next() != Some("git") || it.next() != Some("version") {
        return None;
    }
    it.next().map(str::to_string)
}

pub fn status() -> GitStatus {
    let found = crate::sync::resolve_git();
    let version = found
        .as_ref()
        .and_then(|p| run_hidden(&PathBuf::from(p), &["--version"], Duration::from_secs(10)).ok())
        .and_then(|out| version_of(&String::from_utf8_lossy(&out.stdout)));
    // 有版本才算真的能用：路径存在但跑不出版本号，说明那份 git 是坏的
    let ready = version.is_some();
    GitStatus {
        available: ready,
        path: if ready { found } else { None },
        installer: if ready { "" } else { installer_channel() },
        version,
    }
}

/// 在 PATH 和几个常见安装目录里找某个工具。
///
/// macOS 从 Dock/Finder 启动时进程 PATH 只有系统那几个目录（不含 /opt/homebrew/bin），
/// 所以不能只靠 `which`，常见位置必须显式列出来。
fn find_tool(name: &str, extra_dirs: &[PathBuf]) -> Option<PathBuf> {
    let file_name = if cfg!(target_os = "windows") { format!("{name}.exe") } else { name.to_string() };
    for dir in extra_dirs {
        let candidate = dir.join(&file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(&file_name))
        .find(|candidate| candidate.is_file())
}

fn home_directories() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for var in ["HOME", "USERPROFILE"] {
        if let Some(v) = std::env::var_os(var) {
            let p = PathBuf::from(v);
            if p.is_dir() {
                dirs.push(p.clone());
                dirs.push(p.join("bin"));
            }
        }
    }
    dirs
}

/// `%LOCALAPPDATA%`。只在 Windows 上有意义（winget 的应用执行别名就在它下面），
/// 别的平台这个变量根本不存在，取不到就是 None，不必额外分平台写两遍
fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_dir())
}

/// 跑一条命令并收住输出，超时就把进程杀掉。
///
/// 不能直接用 piped + `wait_with_output`：那样没有超时，包管理器停在一个等不到的
/// 确认上时，界面就永远转圈。这里把等待放到线程里，主调用方按超时收场，
/// 同时保证输出被读干（管道写满会让子进程卡住，看起来像超时其实是假死）。
fn run_with_timeout(program: &PathBuf, args: &[&str], timeout: Duration, hidden: bool) -> Result<std::process::Output, String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    if hidden {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hidden;

    let child = cmd.spawn().map_err(|e| format!("launch-failed: {e}"))?;
    let pid = child.id();
    let (sender, receiver) = mpsc::sync_channel::<std::process::Output>(1);
    std::thread::spawn(move || {
        if let Ok(output) = child.wait_with_output() {
            let _ = sender.send(output);
        }
    });
    match receiver.recv_timeout(timeout) {
        Ok(output) => Ok(output),
        Err(_) => {
            kill(pid);
            Err("timed-out".to_string())
        }
    }
}

fn kill(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
        let _ = cmd.spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).spawn();
    }
}

/// 安装类命令只看成败，输出不读回来：重定向进日志文件。
/// 走管道的话，brew 这种话痨把 64 KB 管道写满就会堵死，看起来像超时，其实是假死。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn run_to_log(program: &PathBuf, args: &[&str], timeout: Duration, log: &PathBuf) -> Result<bool, String> {
    let file = std::fs::OpenOptions::new().create(true).append(true).open(log)
        .map_err(|e| format!("log-open-failed: {e}"))?;
    // stdout 与 stderr 各拿一份句柄写同一个文件，装失败时两份输出都留得下
    let stderr = file.try_clone().map_err(|e| format!("log-open-failed: {e}"))?;
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::from(file)).stderr(Stdio::from(stderr));
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let child = cmd.spawn().map_err(|e| format!("launch-failed: {e}"))?;
    let pid = child.id();
    let (sender, receiver) = mpsc::sync_channel::<std::io::Result<std::process::ExitStatus>>(1);
    std::thread::spawn(move || {
        let mut child = child;
        let _ = sender.send(child.wait());
    });
    match receiver.recv_timeout(timeout) {
        Ok(Ok(status)) => Ok(status.success()),
        Ok(Err(e)) => Err(format!("wait-failed: {e}")),
        Err(_) => {
            kill(pid);
            Err("timed-out".to_string())
        }
    }
}

fn run_hidden(program: &PathBuf, args: &[&str], timeout: Duration) -> Result<std::process::Output, String> {
    run_with_timeout(program, args, timeout, true)
}

/* ------------------------------------------------------------------ */
/* macOS：Homebrew                                                     */
/* ------------------------------------------------------------------ */

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn brew_program() -> Option<PathBuf> {
    // Apple Silicon 在 /opt/homebrew，Intel 在 /usr/local，两个都得试
    let mut dirs = vec![PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")];
    dirs.extend(home_directories());
    find_tool("brew", &dirs)
}

/* ------------------------------------------------------------------ */
/* Windows：winget                                                     */
/* ------------------------------------------------------------------ */

/// Git for Windows 在 winget 社区仓库里的包 id
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const WINGET_GIT_PACKAGE: &str = "Git.Git";

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn winget_program() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(local) = local_app_data() {
        // 应用执行别名（App Execution Alias）就在这里；用户可能把别名关掉，
        // 那时这个文件存在但调不起来，错误会以「不可用」的形式回报
        dirs.push(local.join(r"Microsoft\WindowsApps"));
    }
    dirs.extend(home_directories());
    find_tool("winget", &dirs)
}

/// 交给 winget 的一种命令行形态。一条命令不够用，因为决定成败的两个参数
/// 取决于包本身而不取决于调用方：
/// - 不带 `--source winget` 时，装了 msstore 源的机器会停在一份 `--silent`
///   无法回答的协议确认上；
/// - 只支持机器级安装的包会直接拒绝 `--scope user`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
enum WingetAttempt {
    Unscoped,
    UserScope,
    MachineScope,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
impl WingetAttempt {
    /// 不提权的阶梯顺序：先按以前的写法（让包自己挑 scope），
    /// 再试用户级——那是缺管理员权限时唯一还能成功的一档。
    /// 只有非提权的几种都吃闭门羹，才去弹 UAC。
    const LADDER: [WingetAttempt; 2] = [WingetAttempt::Unscoped, WingetAttempt::UserScope];

    fn args(self, package_id: &str) -> Vec<String> {
        let mut args = vec![
            "install".to_string(),
            "--id".to_string(),
            package_id.to_string(),
            "--exact".to_string(),
            "--source".to_string(),
            "winget".to_string(),
            "--silent".to_string(),
            "--accept-package-agreements".to_string(),
            "--accept-source-agreements".to_string(),
        ];
        let scope = match self {
            WingetAttempt::Unscoped => None,
            WingetAttempt::UserScope => Some("user"),
            WingetAttempt::MachineScope => Some("machine"),
        };
        if let Some(scope) = scope {
            args.push("--scope".to_string());
            args.push(scope.to_string());
        }
        args
    }
}

/// winget 自己那套 `APPINSTALLER_CLI_ERROR_*`（facility 0x8A15）与两个 Win32 提权码。
/// 匹配完整码值而不是低 16 位，避免某个尾部相同的 Win32 错误被读成 winget 码。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
mod winget_codes {
    /// APPINSTALLER_CLI_ERROR_PACKAGE_ALREADY_INSTALLED
    pub const ALREADY_INSTALLED: u32 = 0x8A15_002B;
    /// APPINSTALLER_CLI_ERROR_UPDATE_NOT_APPLICABLE：已装且是最新
    pub const NO_UPGRADE_APPLICABLE: u32 = 0x8A15_0016;
    /// APPINSTALLER_CLI_ERROR_NO_APPLICABLE_INSTALLER
    pub const NO_APPLICABLE_INSTALLER: u32 = 0x8A15_0061;
    /// APPINSTALLER_CLI_ERROR_INSTALLER_BLOCKED_BY_POLICY
    pub const BLOCKED_BY_POLICY: u32 = 0x8A15_002D;
    /// APPINSTALLER_CLI_ERROR_NO_APPLICATIONS_FOUND
    pub const PACKAGE_NOT_FOUND: u32 = 0x8A15_0018;
    /// APPINSTALLER_CLI_ERROR_SOURCE_NOT_CONFIGURED
    pub const SOURCE_NOT_CONFIGURED: u32 = 0x8A15_00A5;
    /// APPINSTALLER_CLI_ERROR_CLIREPAIR_FAILED：别名在，但 winget 跑不起来
    pub const CLI_REPAIR_FAILED: u32 = 0x8A15_0003;
    /// APPINSTALLER_CLI_ERROR_PACKAGE_IN_USE
    pub const PACKAGE_IN_USE: u32 = 0x8A15_0064;
    /// ERROR_INSTALL_USEREXIT：用户在提权对话框上按了否
    pub const ELEVATION_DECLINED: u32 = 0x8007_012C;
    /// ERROR_ELEVATION_REQUIRED
    pub const ELEVATION_REQUIRED: u32 = 0x8007_04C7;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WingetOutcome {
    /// 装好了，或者本来就装着。最终结论由「磁盘上到底有没有 git」说了算
    Succeeded,
    /// winget 本身服务不了这次请求（别名被关、没有可用源、没网）。
    /// 换一种命令行形态也救不回来，所以直接停止并说明原因
    Unrecoverable,
    /// 需要管理员权限，非提权那次给不了
    NeedsElevation,
    /// 这一次尝试的真失败，值得换个形态再来
    Failed,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn classify_winget_status(code: u32) -> WingetOutcome {
    use winget_codes::*;
    match code {
        0 | ALREADY_INSTALLED | NO_UPGRADE_APPLICABLE => WingetOutcome::Succeeded,
        NO_APPLICABLE_INSTALLER
        | BLOCKED_BY_POLICY
        | PACKAGE_NOT_FOUND
        | SOURCE_NOT_CONFIGURED
        | CLI_REPAIR_FAILED => WingetOutcome::Unrecoverable,
        ELEVATION_DECLINED | ELEVATION_REQUIRED | PACKAGE_IN_USE => WingetOutcome::NeedsElevation,
        _ => WingetOutcome::Failed,
    }
}

/// 退出码不在表里时，用 winget 打印的话再判一次。有两类后果只在文字里能分辨：
/// 用户拒绝提权，以及源协议根本没被接受过——两者都会以通用失败的形式出现。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn classify_winget_output(output: &str) -> Option<WingetOutcome> {
    let text = output.to_ascii_lowercase();
    if text.contains("already installed") || text.contains("no applicable upgrade") {
        return Some(WingetOutcome::Succeeded);
    }
    if text.contains("administrator")
        || text.contains("elevated")
        || text.contains("elevation")
        || text.contains("run as admin")
    {
        return Some(WingetOutcome::NeedsElevation);
    }
    if text.contains("no official windows package manager source")
        || text.contains("found no source")
        || text.contains("source agreement")
        || text.contains("the term 'winget'")
        || text.contains("is not recognized")
        // 下载不了的机器，要管理员权限也白搭：在网络故障之上再弹一个 UAC
        // 只会让人觉得「处处是坑」
        || text.contains("server is unavailable")
        || text.contains("internet")
        || text.contains("download")
        || text.contains("unable to connect")
        || text.contains("the server returned")
    {
        return Some(WingetOutcome::Unrecoverable);
    }
    None
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn classify_winget(code: u32, output: &str) -> WingetOutcome {
    match classify_winget_status(code) {
        WingetOutcome::Failed => classify_winget_output(output).unwrap_or(WingetOutcome::Failed),
        outcome => outcome,
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn run_winget(winget: &PathBuf, attempt: WingetAttempt, package_id: &str, data_dir: &Path) -> Result<WingetOutcome, String> {
    let args = attempt.args(package_id);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    // 一次完全不回答的尝试，换个形态也不会回答，所以超时直接收尾，不再往下走阶梯
    let output = run_hidden(winget, &refs, WINGET_TIMEOUT)
        .map_err(|e| if e == "timed-out" { "winget-install-timeout".to_string() } else { "winget-launch-failed".to_string() })?;
    let code = output.status.code().unwrap_or(-1) as u32;
    let report = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let outcome = classify_winget(code, &report);
    if outcome != WingetOutcome::Succeeded {
        // 退出码和安装器原话都该留在日志里，但太长了，不适合当句子给用户看
        note(&format!("winget {code:#010x}: {}", report.trim()), data_dir);
    }
    Ok(outcome)
}

/// 装完之后必须让 sync 重新找一遍：`GIT_CACHE` 里可能还存着「找不到」这个旧结论
/// 安装过程的落点。用户在按钮上看到的是一句话，排查要靠这份日志：
/// brew/winget 的原话、退出码、复验结果都在里面
fn install_log(data_dir: &Path) -> PathBuf {
    data_dir.join("git-install.log")
}

fn note(line: &str, data_dir: &Path) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(install_log(data_dir)) {
        let _ = f.write_all(format!("[{}] {}\n", chrono::Utc::now().to_rfc3339(), line).as_bytes());
    }
}

fn recheck_git() -> bool {
    crate::sync::forget_git();
    crate::sync::resolve_git().is_some()
}

/// 在 Windows 上安装 git：几种命令行依次试过，最后才提权，
/// 并且一切结论都以「盘上到底有没有」为终判。
#[cfg(target_os = "windows")]
fn install_git_windows(data_dir: &Path) -> Result<(), String> {
    let winget = winget_program().ok_or("winget-missing")?;
    for attempt in WingetAttempt::LADDER {
        match run_winget(&winget, attempt, WINGET_GIT_PACKAGE, data_dir)? {
            // 无论退出码怎么说，机器上有 git 才是唯一要紧的问题
            WingetOutcome::Succeeded => {
                if recheck_git() {
                    return Ok(());
                }
                // 安装器收尾时才写注册表；Git for Windows 装在 Program Files\Git\cmd，
                // sync 的候选路径里本来就有它，所以等一下再认一次通常就能认出来
                std::thread::sleep(RETRY_AFTER_INSTALL);
                if recheck_git() {
                    return Ok(());
                }
                return Err("install-missing-binary".to_string());
            }
            WingetOutcome::Unrecoverable => return Err("winget-unavailable".to_string()),
            // 继续往下试：对「需要管理员」回话的包，用户级安装可能照样能成
            WingetOutcome::NeedsElevation | WingetOutcome::Failed => continue,
        }
    }
    install_with_elevation(data_dir)
}

/// 非提权的几种形态都被拒之后，才弹一次 UAC。
/// 提权对话框本身，就是「一个本该直接生效的按钮看起来坏了」的主要来源。
#[cfg(target_os = "windows")]
fn install_with_elevation(data_dir: &Path) -> Result<(), String> {
    // 这里不复用已经解析出来的 winget 路径：提权之后是另一个进程在找它，
    // 交给 PowerShell 按机器级 PATH 解析，正好绕开「别名指向用户目录」的情况
    let script = format!(
        "$p = Start-Process -FilePath winget.exe -ArgumentList '{}' -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode",
        WingetAttempt::MachineScope
            .args(WINGET_GIT_PACKAGE)
            .iter()
            .map(|a| format!("'{a}'"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let output = run_with_timeout(
        &powershell(),
        &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script],
        WINGET_ELEVATED_TIMEOUT,
        true,
    )
    // 要么没有 powershell，要么对话框根本没被回答；两者都不是「用户点了否」
    .map_err(|_| "winget-launch-failed".to_string())?;

    let code = output.status.code().unwrap_or(-1) as u32;
    let report = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    // 这是唯一一处用户能靠「再按一次按钮」解决的失败，所以单独给一句话
    if code == 1223 || elevation_declined(&report) {
        // PowerShell 把「对话框被关掉」报成异常而非退出码；Start-Process 在子进程
        // 回 1223（ERROR_CANCELLED）时也是这个表现
        note(&format!("elevation declined (code {code:#x})"), data_dir);
        return Err("winget-elevation-declined".to_string());
    }
    note(&format!("elevated winget exit {code:#x}: {}", report.trim()), data_dir);
    std::thread::sleep(RETRY_AFTER_INSTALL);
    if recheck_git() {
        return Ok(());
    }
    Err("install-missing-binary".to_string())
}

/// 宿主 shell 是否说了「提权对话框被取消」。PowerShell 对这个动作的表述
/// 是 OperationCanceledException / “The operation was canceled by the user”，
/// 这是唯一留下文字痕迹的地方。
#[cfg(target_os = "windows")]
fn elevation_declined(report: &str) -> bool {
    let text = report.to_ascii_lowercase();
    text.contains("canceled by the user")
        || text.contains("cancelled by the user")
        || text.contains("operationwas_canceled")
        || text.contains("this operation requires elevation")
}

#[cfg(target_os = "windows")]
fn powershell() -> PathBuf {
    if let Some(sys) = std::env::var_os("SystemRoot") {
        let candidate = PathBuf::from(sys).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("powershell.exe")
}

/// 点下「安装 Git」之后发生的事。返回 Ok 表示 git 已经可用（界面随即复验并放行同步）
pub fn install(data_dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let brew = brew_program().ok_or("homebrew-missing")?;
        let log = install_log(data_dir);
        note(&format!("brew install git -> {}", brew.display()), data_dir);
        let ok = run_to_log(&brew, &["install", "git"], BREW_TIMEOUT, &log)?;
        if !ok {
            return Err("homebrew-install-failed".to_string());
        }
        if recheck_git() {
            return Ok(());
        }
        // brew 刚写完 keg 与链接，给它一点时间
        std::thread::sleep(RETRY_AFTER_INSTALL);
        if recheck_git() {
            return Ok(());
        }
        Err("install-missing-binary".to_string())
    }
    #[cfg(target_os = "windows")]
    {
        note("winget install Git.Git", data_dir);
        install_git_windows(data_dir)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = data_dir;
        Err("installer-unsupported".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 「已经装了」必须算成功。把它当失败，正是让一键安装在一台本来正常的机器上
    /// 反复报错的原因
    #[test]
    fn winget_says_already_installed_is_not_a_failure() {
        use winget_codes::*;
        assert_eq!(classify_winget_status(ALREADY_INSTALLED), WingetOutcome::Succeeded);
        assert_eq!(classify_winget_status(NO_UPGRADE_APPLICABLE), WingetOutcome::Succeeded);
        assert_eq!(classify_winget_status(0), WingetOutcome::Succeeded);
    }

    /// 没有可用源、被策略拦下这类问题，换命令行形态也救不回来，
    /// 必须让批次停下，而不是继续弹第二、第三个对话框
    #[test]
    fn winget_environment_problems_stop_the_ladder() {
        use winget_codes::*;
        for code in [SOURCE_NOT_CONFIGURED, BLOCKED_BY_POLICY, PACKAGE_NOT_FOUND, CLI_REPAIR_FAILED, NO_APPLICABLE_INSTALLER] {
            assert_eq!(classify_winget_status(code), WingetOutcome::Unrecoverable, "{code:#x}");
        }
        for code in [ELEVATION_REQUIRED, ELEVATION_DECLINED, PACKAGE_IN_USE] {
            assert_eq!(classify_winget_status(code), WingetOutcome::NeedsElevation, "{code:#x}");
        }
    }

    /// 完全没在表里的码，只有文字明确说了什么才算数；否则保持 Failed 继续下一档。
    /// 「只在表里没有时才读文字」正是防止一次真正的下载错误被误读成提权问题的关键
    #[test]
    fn wording_only_decides_unclassified_codes() {
        assert_eq!(classify_winget(0x8007_0005, "需要管理员权限 please run as administrator"), WingetOutcome::NeedsElevation);
        assert_eq!(classify_winget(0x8007_0005, "Package is already installed"), WingetOutcome::Succeeded);
        assert_eq!(classify_winget(0x8007_0005, "something went wrong"), WingetOutcome::Failed);
        // 已分类的码不被文字覆盖：表是精确的
        assert_eq!(classify_winget(winget_codes::ALREADY_INSTALLED, "unable to connect to the internet"), WingetOutcome::Succeeded);
    }

    /// 网络/源不可用属于环境问题：在下载失败之上再弹一次 UAC 只会更糟
    #[test]
    fn network_trouble_is_not_an_elevation_problem() {
        assert_eq!(classify_winget(1, "Failed to download the package"), WingetOutcome::Unrecoverable);
        assert_eq!(classify_winget(1, "The server is unavailable"), WingetOutcome::Unrecoverable);
        assert_eq!(classify_winget(1, "the term 'winget' is not recognized"), WingetOutcome::Unrecoverable);
    }

    /// 用户级那一档是缺管理员权限时唯一还可能成功的路径，必须排在提权之前
    #[test]
    fn unelevated_rungs_come_before_elevation() {
        assert_eq!(WingetAttempt::LADDER, [WingetAttempt::Unscoped, WingetAttempt::UserScope]);
    }

    #[test]
    fn winget_command_line_is_pinned_to_the_community_source() {
        let args = WingetAttempt::MachineScope.args(WINGET_GIT_PACKAGE);
        let joined = args.join(" ");
        assert!(joined.contains("--source winget"), "{joined}");
        assert!(joined.contains("--id Git.Git --exact"), "{joined}");
        assert!(joined.contains("--accept-package-agreements"), "{joined}");
        assert!(joined.contains("--scope machine"), "{joined}");
        assert!(!WingetAttempt::Unscoped.args(WINGET_GIT_PACKAGE).join(" ").contains("--scope"));
    }

    #[test]
    fn version_is_read_out_of_the_real_output() {
        assert_eq!(version_of("git version 2.50.1 (Apple Git-155)").as_deref(), Some("2.50.1"));
        assert_eq!(version_of("git version 2.47.1.windows.2").as_deref(), Some("2.47.1.windows.2"));
        assert_eq!(version_of("nothing like that"), None);
    }

    /// 界面上的安装按钮完全依赖这个字段，平台判错就会给出一个点了没用的按钮
    #[test]
    fn installer_channel_matches_the_platform() {
        let channel = installer_channel();
        if cfg!(target_os = "macos") {
            assert_eq!(channel, "homebrew");
        } else if cfg!(target_os = "windows") {
            assert_eq!(channel, "winget");
        } else {
            assert_eq!(channel, "");
        }
    }

    /// git 在探测范围内（这台开发机要么装了 CLT 要么装了 brew）
    #[test]
    fn status_reports_the_git_it_found() {
        let status = status();
        if cfg!(any(target_os = "macos", target_os = "windows")) {
            assert!(status.available, "开发机上应该能找到一个 git：{:?}", status);
            assert!(status.version.is_some(), "版本号要能解析出来：{:?}", status);
            assert!(status.path.unwrap().contains("git"));
            assert_eq!(status.installer, "", "已就绪时不该再给安装通道");
        }
    }
}
