//! 应用内升级：把安装包与 `latest.json` 清单放在仓库的 release 分支上，
//! 客户端直接按 HTTP 取用，无需额外的发布服务器。
//!
//! 以前这里是拿 git 当下载器用的：`git clone --depth 1 release` 把整条分支
//! 连历史带安装包拉进 `updates/`。代价有两个：一是没有 git 的机器连升级都点不动
//! （装 git 这件事本身就得先能升级），二是仓库历史会一路涨到几百 MB
//! （本机实测 143 MB），每次检查更新都要搬一遍。
//! 现在只剩两个 GET：latest.json 与用户真正要装的那一个安装包。

use crate::models::{Settings, UpdateInfo};
use anyhow::{anyhow, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const RELEASE_BRANCH: &str = "release";

/// 升级来源固定为官方仓库，与用户自己的笔记同步仓库无关
pub const RELEASE_REPO: &str = "https://git.unissense.tech/mula/nex_crab.git";

/// 清单很小，20 秒还不回来就是网络不通，别让用户干等
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
/// 安装包十几 MB，慢链路也要给到十分钟
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// 清单被人塞进几百 MB 东西时，别把它整份读进内存
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    assets: HashMap<String, Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    file: String,
    #[serde(default)]
    size: i64,
    /// 安装包指纹。老清单里可能没有这个字段，为空时退化成只比大小
    #[serde(default)]
    sha256: String,
}

pub fn current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

pub fn update_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

fn platform_key() -> &'static str {
    #[cfg(target_os = "windows")]
    { "windows" }
    #[cfg(target_os = "macos")]
    { "macos" }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    { "linux" }
}

/// 按数字段比较版本号，忽略前缀 v 与预发布后缀
fn cmp_version(a: &str, b: &str) -> i32 {
    fn parts(v: &str) -> Vec<i64> {
        v.trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .map(|s| s.parse::<i64>().unwrap_or(0))
            .collect()
    }
    let (pa, pb) = (parts(a), parts(b));
    for i in 0..pa.len().max(pb.len()) {
        let x = *pa.get(i).unwrap_or(&0);
        let y = *pb.get(i).unwrap_or(&0);
        if x != y { return if x > y { 1 } else { -1 }; }
    }
    0
}

/// 更新目录同一时刻只允许一个网络动作。
///
/// 启动自查和用户点「检查更新」都是 async 命令，两条并发时若都往同一个
/// `updates/` 里写同一个安装包，后动身的那个会把前一个的半截文件当成完整包。
static UPDATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 清单地址。默认从官方仓库的 release 分支推出来；
/// `CRAB_UPDATE_URL` 可以整条换掉，用于测试或临时指向别的发布位。
const ENV_UPDATE_URL: &str = "CRAB_UPDATE_URL";

pub fn manifest_url() -> String {
    if let Ok(v) = std::env::var(ENV_UPDATE_URL) {
        let v = v.trim().to_string();
        if !v.is_empty() { return v; }
    }
    raw_url("latest.json")
}

/// release 分支上某个文件的直连地址。
///
/// Gitea 的 raw 路由是 `/<owner>/<repo>/raw/branch/<分支>/<文件>`，由仓库地址推出来，
/// 不再需要把整条分支 clone 到本地。
fn raw_url(file: &str) -> String {
    let base = RELEASE_REPO.strip_suffix(".git").unwrap_or(RELEASE_REPO);
    format!("{}/raw/branch/{}/{}", base, RELEASE_BRANCH, file)
}

/// 安装包地址：与清单同目录，只把文件名换掉。
///
/// 跟 nex_shift / nex_squid 一样从清单地址推导，而不是各算各的——
/// 这样 `CRAB_UPDATE_URL` 指到哪（包括测试用的 file:// 目录），
/// 安装包就跟着从哪儿下，测试走的和生产是同一条代码路径。
fn asset_url(file: &str) -> String {
    let manifest = manifest_url();
    let base = manifest.rsplit_once('/').map(|(head, _)| head).unwrap_or("");
    format!("{}/{}", base, file)
}

/// 清单落一份在本地：安装时要拿它核对安装包的指纹，不必为此再请求一次
pub fn manifest_path(data_dir: &Path) -> PathBuf {
    data_dir.join("updates").join("latest.json")
}

/// 拉清单。失败时保留磁盘上那份旧的——检查更新失败不该让「立即更新」也跟着瘫痪
fn fetch_manifest(settings: &Settings, data_dir: &Path) -> Result<Manifest> {
    let url = manifest_url();
    let text = fetch_text(&with_credentials(&url, settings))
        .map_err(|e| anyhow!("无法读取发布清单：{}", e))?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| anyhow!("latest.json 解析失败：{}", e))?;
    let path = manifest_path(data_dir);
    if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
    let _ = std::fs::write(&path, &text);
    Ok(manifest)
}

/// 用系统自带的 HTTP 客户端取一个文件。
///
/// 刻意不引 HTTP crate：树里那个 reqwest 是 tauri 带进来的，没编 TLS 后端，
/// 要用就得再拖进 rustls + ring（C 与汇编），而 Windows 安装包是在 mac 上
/// 交叉编译出来的。系统客户端在两个平台上都是现成的，且自带系统信任库。
fn download(url: &str, destination: &Path, timeout: Duration) -> Result<(), String> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_file(destination);

    #[cfg(not(target_os = "windows"))]
    let (program, args): (&str, Vec<String>) = (
        "/usr/bin/curl",
        vec![
            "--fail".into(),
            "--silent".into(),
            "--show-error".into(),
            "--location".into(),
            "--max-time".into(),
            timeout.as_secs().to_string(),
            "--output".into(),
            destination.to_string_lossy().to_string(),
            url.to_string(),
        ],
    );
    #[cfg(target_os = "windows")]
    let (program, args): (&str, Vec<String>) = {
        let script = format!(
            "$ProgressPreference='SilentlyContinue'; Invoke-WebRequest -UseBasicParsing -TimeoutSec {} -Uri '{}' -OutFile '{}'",
            timeout.as_secs(),
            url.replace('\'', "''"),
            destination.to_string_lossy().replace('\'', "''")
        );
        (
            "powershell.exe",
            vec!["-NoProfile".into(), "-NonInteractive".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-Command".into(), script],
        )
    };

    let mut cmd = Command::new(program);
    cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("无法启动下载：{}", e))?;

    // 自己轮询而不是 wait_with_output：这样超时能真正掐掉进程，
    // 也不会因为没人读 stderr 而让它在管道写满处假死
    let deadline = Instant::now() + timeout + Duration::from_secs(10);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("下载超过 {:?} 没有结束", timeout));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    };
    if !status.success() {
        let mut detail = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let _ = stderr.read_to_string(&mut detail);
        }
        let detail = detail.trim().to_string();
        return Err(if detail.is_empty() {
            format!("下载失败（退出码 {}）", status.code().unwrap_or(-1))
        } else {
            detail
        });
    }
    if destination.is_file() { Ok(()) } else { Err("下载没有产出文件".into()) }
}

/// 取一段小文本（只有清单用），先落到临时文件再读，避免管道写满
fn fetch_text(url: &str) -> Result<String, String> {
    let target = std::env::temp_dir().join(format!("crab-manifest-{}.json", uuid::Uuid::new_v4()));
    let result = (|| -> Result<String, String> {
        download(url, &target, FETCH_TIMEOUT)?;
        let size = std::fs::metadata(&target).map_err(|e| e.to_string())?.len();
        if size > MAX_MANIFEST_BYTES {
            return Err(format!("latest.json 异常偏大（{} 字节，上限 {}）", size, MAX_MANIFEST_BYTES));
        }
        std::fs::read_to_string(&target).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_file(&target);
    result
}

pub fn sha256_of(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0_u8; 128 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 { break; }
        digest.update(&buffer[..read]);
    }
    Ok(hex::encode(digest.finalize()))
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}

/// 核对指纹。安装包是先落地、再交给安装程序的，中间躺在一个可写目录里，
/// 装之前必须再确认一次它没被改动过。清单里没有指纹的老版本发布，退化成只比大小。
fn verify_artifact(path: &Path, size: i64, sha256: &str) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() {
        return Err("下载到的不是一个普通文件".into());
    }
    if size > 0 && meta.len() != size as u64 {
        return Err(format!("安装包大小不符：清单写 {}，实际 {}", size, meta.len()));
    }
    if is_sha256_hex(sha256) {
        let actual = sha256_of(path)?;
        if !actual.eq_ignore_ascii_case(sha256) {
            return Err(format!("安装包指纹不符：清单写 {}，实际 {}", sha256, actual));
        }
    }
    Ok(())
}

/// 装完新包之后清掉旧安装包。缓存目录以前是 git 工作区，会随分支历史一路膨胀；
/// 现在只留当前要装的这一个。
fn prune_installers(dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path == keep || !path.is_file() { continue; }
        if name.ends_with(".dmg") || name.ends_with(".exe") || name.ends_with(".msi") {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// 更新过程的排障日志：与升级助手共用数据目录里的 update.log。
/// 收的是 data_dir 本身（以前收 updates 缓存目录、靠 parent() 往上退一层，
/// 换成 HTTP 之后已经没有那层缓存目录了）
fn log_update(data_dir: &Path, msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir.join("update.log")) {
        let _ = writeln!(f, "{} updater: {}", chrono::Utc::now().to_rfc3339(), msg);
    }
}

/// 检查更新：只取 latest.json 这一个几百字节的小文件。
///
/// `settings` 里的仓库凭据是留给私有发布仓库的：用户填了自己的 git 账号时，
/// 顺手用它做 Basic 认证，官方仓库不带也不影响。
pub fn check(settings: &Settings, data_dir: &Path) -> Result<UpdateInfo> {
    let current = current_version();
    let manifest = fetch_manifest(settings, data_dir)?;

    let asset = manifest.assets.get(platform_key());
    let file = asset.map(|a| a.file.clone()).unwrap_or_default();
    let size = asset.map(|a| a.size).unwrap_or(0);

    let info = UpdateInfo {
        current: current.clone(),
        latest: manifest.version.clone(),
        notes: manifest.notes,
        asset: file,
        size,
        has_update: cmp_version(&manifest.version, &current) > 0,
    };
    log_update(
        data_dir,
        &format!("检查更新：本机 {}，远端 {}，{}", current, info.latest, if info.has_update { "有更新" } else { "已最新" }),
    );
    Ok(info)
}

/// 取安装包：已经在本地且指纹对得上就直接用，否则按需下载这一个文件。
///
/// 返回的路径交给 install()，那里装之前还会再核一次指纹——
/// 中间这段时间文件躺在一个可写目录里。
pub fn download_asset(settings: &Settings, data_dir: &Path, file: &str) -> Result<PathBuf> {
    if file.trim().is_empty() {
        return Err(anyhow!("没有找到当前平台对应的安装包"));
    }
    // 文件名来自清单，且会拼进下载命令，先掐掉穿越
    if file.contains('/') || file.contains('\\') || file.contains("..") {
        return Err(anyhow!("安装包名称不合法"));
    }
    let _guard = UPDATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let dir = update_dir(data_dir);
    let target = dir.join(file);

    // 清单里的指纹与大小。拉不到清单时退一步：本地已有同名文件就先用它，
    // 顶多是少了一次校验，不该让用户连已经下好的包都用不上
    let manifest = fetch_manifest(settings, data_dir).ok();
    let asset = manifest.as_ref().and_then(|m| m.assets.get(platform_key())).filter(|a| a.file == file);
    let (size, sha) = asset.map(|a| (a.size, a.sha256.clone())).unwrap_or((0, String::new()));

    if target.is_file() {
        match verify_artifact(&target, size, &sha) {
            Ok(()) => return Ok(target),
            Err(e) => {
                log_update(data_dir, &format!("本地安装包不可用，重新下载：{}", e));
                let _ = std::fs::remove_file(&target);
            }
        }
    }

    // 日志里只记不带令牌的地址
    let url = with_credentials(&asset_url(file), settings);
    log_update(data_dir, &format!("开始下载 {}（{}）", file, asset_url(file)));
    download(&url, &target, DOWNLOAD_TIMEOUT).map_err(|e| anyhow!("下载安装包失败：{}", e))?;
    if let Err(e) = verify_artifact(&target, size, &sha) {
        // 校验不过的半截包留在原地只会被下次当成可用文件，删掉让下一次重新下载
        let _ = std::fs::remove_file(&target);
        return Err(anyhow!("校验安装包失败：{}", e));
    }
    prune_installers(&dir, &target);
    log_update(data_dir, &format!("下载完成 {}（{} 字节）", file, target.metadata().map(|m| m.len()).unwrap_or(0)));
    Ok(target)
}

/// 私有发布仓库要用的 `user:token`，并做 URL 转义
fn http_credentials(settings: &Settings) -> Option<String> {
    let user = settings.git_user.trim();
    let token = settings.git_token.trim();
    if user.is_empty() || token.is_empty() { return None; }
    Some(format!("{}:{}", crate::sync::pct(user), crate::sync::pct(token)))
}

/// 把凭据塞进 URL 的 userinfo 段。官方仓库不带令牌也能取，私有发布仓库才用得上。
fn with_credentials(url: &str, settings: &Settings) -> String {
    let Some(cred) = http_credentials(settings) else { return url.to_string() };
    // 只给 http(s) 加令牌：file:// 之类的本地地址带上凭据反而取不到
    if !url.starts_with("http://") && !url.starts_with("https://") { return url.to_string(); }
    match url.split_once("://") {
        Some((scheme, rest)) => format!("{}://{}@{}", scheme, cred, rest),
        None => url.to_string(),
    }
}

/// 升级日志：写在数据目录里，出问题时有据可查
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn log_line(path: &Path, msg: &str) {
    use std::io::Write;
    let line = format!("{} {}\n", chrono::Utc::now().to_rfc3339(), msg);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// 把安装包复制到临时目录再执行：同步缓存目录随时可能被 git reset 覆盖，
/// 安装过程中源文件消失会直接失败。
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn stage_setup(path: &Path) -> Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| anyhow!("安装包名称不合法"))?
        .to_os_string();
    let dir = std::env::temp_dir().join("crab-update");
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(name);
    std::fs::copy(path, &target)
        .map_err(|e| anyhow!("无法复制安装包到临时目录：{}", e))?;
    Ok(target)
}

/// 复制一份自身当助手。
///
/// 不能直接复用安装目录里的程序：新版本马上就要覆盖它，正在运行的实例会把文件锁住。
/// Windows 上还有另一层原因——「程序把自己复制到临时目录再执行」本身就是杀软的敏感特征，
/// 所以放在应用自己的数据目录里，行为看起来就是一次普通的自我更新。
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn stage_helper(data_dir: &Path) -> Result<PathBuf> {
    let current = std::env::current_exe().map_err(|e| anyhow!("无法定位当前程序：{}", e))?;
    std::fs::create_dir_all(data_dir)?;
    let name = if cfg!(target_os = "windows") { "crab-update-helper.exe" } else { "crab-update-helper" };
    let target = data_dir.join(name);
    for candidate in [target.clone(), data_dir.join(format!("crab-update-helper-{}", std::process::id()))] {
        let _ = std::fs::remove_file(&candidate);
        if std::fs::copy(&current, &candidate).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&candidate, std::fs::Permissions::from_mode(0o755));
            }
            return Ok(candidate);
        }
    }
    Err(anyhow!("无法准备升级助手"))
}

/// 清掉老版本留下的 git 工作区：`.git` 里是整条 release 分支的历史（本机实测 126 MB），
/// README.md 也是那个工作区带下来的。换成 HTTP 通道之后它们都是纯垃圾，
/// 白占磁盘又没人会去清，所以启动时顺手删一次（不存在时什么都不做）。
pub fn cleanup_legacy_cache(data_dir: &Path) {
    let dir = update_dir(data_dir);
    for name in [".git", "README.md"] {
        let path = dir.join(name);
        let result = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        if result.is_ok() {
            log_update(data_dir, &format!("清理升级缓存里遗留的 {}", name));
        }
    }
}

/// 启动时清掉上一轮留下的助手副本（正在运行的那个删不掉，忽略即可）
pub fn cleanup_helpers(data_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(data_dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("crab-update-helper") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/* ------------------------------------------------------------------ */
/* 安装：让 Crab 自己当升级助手，不经过任何脚本解释器                        */
/* ------------------------------------------------------------------ */

/// 升级助手模式的命令行标记。
///
/// 之前是生成一段脚本交给系统解释器执行（隐藏窗口 + 编码命令），火绒这类安全软件
/// 把这种行为直接判成高危并拦截，升级就卡死在那里。现在改成 Crab 自己当助手：
/// 复制一份自身，用这个标记重新启动，父进程退出后由它跑静默安装、再拉起新版本。
/// 全程只有一个已签名的程序在动，没有解释器参与。
pub const HELPER_FLAG: &str = "--crab-apply-update";

/// 等某个进程退出。用 `OpenProcess` 拿同步句柄，比轮询进程列表省事，
/// 也不会因为进程名相同而认错。拿不到句柄说明它已经不在了。
#[cfg(target_os = "windows")]
fn wait_for_exit(pid: u32, timeout_ms: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return true;
        }
        let r = WaitForSingleObject(handle, timeout_ms);
        CloseHandle(handle);
        r == WAIT_OBJECT_0
    }
}

/// 解析 `--crab-apply-update <安装包> <旧进程 pid> <装完要拉起的东西> <日志>`
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn parse_helper_args(args: &[String]) -> Option<(PathBuf, u32, PathBuf, PathBuf)> {
    let pos = args.iter().position(|a| a == HELPER_FLAG)?;
    let rest = &args[pos + 1..];
    if rest.len() < 4 {
        return None;
    }
    let pid = rest[1].parse::<u32>().ok()?;
    Some((PathBuf::from(&rest[0]), pid, PathBuf::from(&rest[2]), PathBuf::from(&rest[3])))
}

/// 在 main 里最先调用：命中助手模式就跑完升级并返回 true，调用方直接退出，
/// 不要再去初始化 Tauri（那会拉起 WebView，升级时完全没必要）。
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn run_helper_if_needed() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some((setup, pid, target, log)) = parse_helper_args(&args) else {
        return false;
    };
    apply_update(&setup, pid, &target, &log);
    true
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn run_helper_if_needed() -> bool {
    false
}

#[cfg(target_os = "windows")]
fn apply_update(setup: &Path, pid: u32, target: &Path, log: &Path) {
    log_line(log, "helper start");
    // 安装包要覆盖正在运行的 exe，文件锁没放开就会装失败，所以先等旧进程走完
    let exited = wait_for_exit(pid, 30_000);
    log_line(log, &format!("app exited={} pid={}", exited, pid));
    std::thread::sleep(std::time::Duration::from_millis(500));

    let is_msi = setup
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("msi"))
        .unwrap_or(false);
    let status = if is_msi {
        std::process::Command::new("msiexec")
            .arg("/i")
            .arg(setup)
            .args(["/qn", "/norestart"])
            .status()
    } else {
        std::process::Command::new(setup).arg("/S").status()
    };
    match &status {
        Ok(s) => log_line(log, &format!("install done code={:?}", s.code())),
        Err(e) => log_line(log, &format!("install failed: {}", e)),
    }
    std::thread::sleep(std::time::Duration::from_millis(900));

    // 装完立刻拉起偶尔会被残留的文件锁挡住，失败就重试几次
    for attempt in 0..8 {
        match std::process::Command::new(target).spawn() {
            Ok(mut child) => {
                std::thread::sleep(std::time::Duration::from_millis(2500));
                match child.try_wait() {
                    Ok(None) => {
                        log_line(log, &format!("relaunch ok pid={} attempt={}", child.id(), attempt));
                        return;
                    }
                    Ok(Some(s)) => {
                        log_line(log, &format!("relaunch exited code={:?} attempt={}", s.code(), attempt))
                    }
                    Err(e) => log_line(log, &format!("relaunch wait error: {} attempt={}", e, attempt)),
                }
            }
            Err(e) => log_line(log, &format!("relaunch spawn failed: {} attempt={}", e, attempt)),
        }
        std::thread::sleep(std::time::Duration::from_millis(1200));
    }
    log_line(log, "relaunch gave up");
}

/* ------------------------------------------------------------------ */
/* macOS：挂载 dmg，原地替换 .app，再拉起新版本                          */
/* ------------------------------------------------------------------ */

#[cfg(target_os = "macos")]
extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

/// 没有信号可发送时 `kill(pid, 0)` 只做存在性探测：返回 0 说明进程还活着，
/// 失败且 errno 是 ESRCH(3) 说明进程已经没了，EPERM(1) 说明进程还在、只是不属于当前用户。
/// 为了一个符号不值得引入 libc 依赖，errno 直接走标准库。
#[cfg(target_os = "macos")]
fn process_alive(pid: u32) -> bool {
    let rc = unsafe { kill(pid as i32, 0) };
    if rc == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() != Some(3)
}

/// 等旧进程退出：安装包要覆盖它正在运行的 .app，它没走干净替换就会失败
#[cfg(target_os = "macos")]
fn wait_for_exit(pid: u32, timeout_ms: u32) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms as u64);
    while std::time::Instant::now() < deadline {
        if !process_alive(pid) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    false
}

/// 由可执行文件路径反推它所在的 `.app`。
/// 正常安装是 `/Applications/Crab.app/Contents/MacOS/crab`，
/// 助手模式下会被复制到数据目录，那种情况直接跳过。
#[cfg(target_os = "macos")]
fn app_bundle_of(exe: &Path) -> Option<PathBuf> {
    let mut cur = exe.parent()?;
    while let Some(name) = cur.file_name().and_then(|n| n.to_str()) {
        if name.ends_with(".app") {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
    None
}

#[cfg(target_os = "macos")]
fn current_app_bundle() -> Option<PathBuf> {
    app_bundle_of(&std::env::current_exe().ok()?)
}

/// 程序是不是跑在「每次启动都可能换地方」的位置上——这种位置替换了也白替换。
///
/// - 直接双击 dmg 里的 app：`/Volumes/Crab/Crab.app`，压根没有安装目录。
/// - App Translocation：从 dmg 里直接运行（没先拖进「应用程序」）时，Gatekeeper 会把
///   整个镜像挂到一个随机路径
///   `/private/var/folders/…/AppTranslocation/<uuid>/d/Crab.app`。
///   这条最容易漏：那个目录看着可写、`can_replace` 也过得去，替换「成功」，
///   但下次启动系统又挂出一个新的只读副本，用户看到的版本号永远不动。
#[cfg(target_os = "macos")]
fn runs_from_disk_image(app: &Path) -> bool {
    let text = app.to_string_lossy();
    text.starts_with("/Volumes/") || text.contains("/AppTranslocation/")
}

/// 从挂载点里找到 .app（Tauri 的 dmg 里是 `Crab.app`，再兜一层任意 .app）
#[cfg(target_os = "macos")]
fn find_app_in(mount: &Path) -> Option<PathBuf> {
    let direct = mount.join("Crab.app");
    if direct.join("Contents").join("Info.plist").exists() {
        return Some(direct);
    }
    for entry in std::fs::read_dir(mount).ok()? {
        let path = entry.ok()?.path();
        if path.is_dir()
            && path.extension().and_then(|e| e.to_str()) == Some("app")
            && path.join("Contents").join("Info.plist").exists()
        {
            return Some(path);
        }
    }
    None
}

/// 挂载 dmg，返回挂载点。`-nobrowse` 避免桌面上多一个图标。
#[cfg(target_os = "macos")]
fn mount_dmg(dmg: &Path, mount: &Path) -> Result<()> {
    let point = mount.to_string_lossy().to_string();
    let out = std::process::Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint", &point])
        .arg(dmg)
        .output()
        .map_err(|e| anyhow!("无法执行 hdiutil：{}", e))?;
    if !out.status.success() {
        return Err(anyhow!(
            "hdiutil attach 失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn detach(mount: &Path) {
    let _ = std::process::Command::new("hdiutil")
        .args(["detach", "-quiet", "-force"])
        .arg(mount)
        .output();
}

/// 用新 .app 覆盖旧 .app。
///
/// 顺序很关键：先把新版本 `ditto` 成同级的 `.new`（此时旧版本还在原位、还能启动），
/// 再用两次 `mv` 换名。换名是同目录内的重命名，几乎瞬间完成，"安装位置没有 app"
/// 的空窗期可以忽略。反过来（先挪走旧的再 ditto）会在整个复制过程中让应用消失，
/// 期间磁盘满、进程被杀都会留下半份安装。`ditto` 而非 `cp`：它保留符号链接、
/// 扩展属性与代码签名。
#[cfg(target_os = "macos")]
fn replace_app(src: &Path, dst: &Path, log: &Path) -> Result<()> {
    let staging = PathBuf::from(format!("{}.new", dst.display()));
    let backup = PathBuf::from(format!("{}.old", dst.display()));
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::remove_dir_all(&backup);

    run("ditto", &[src, &staging], log).map_err(|e| anyhow!("ditto 复制新版本失败：{}", e))?;
    // 自签名没有 Apple 公证：从带 quarantine 标记的镜像里复制出来的 app，
    // 下次启动会被 Gatekeeper 重新评估。手动拖出来时系统会清掉这个标记，
    // 我们自己复制就得同样清一次，否则升级完可能直接打不开。
    let _ = std::process::Command::new("xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&staging)
        .output();

    match swap(&backup, dst, &staging, log) {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&backup);
            log_line(log, "swap ok");
            Ok(())
        }
        Err(e) => {
            // 回滚：旧版本必须回到原位
            let _ = std::fs::remove_dir_all(dst);
            if backup.exists() {
                let _ = std::fs::rename(&backup, dst);
            }
            let _ = std::fs::remove_dir_all(&staging);
            Err(anyhow!("替换失败（已回滚到旧版本）：{}", e))
        }
    }
}

#[cfg(target_os = "macos")]
fn swap(backup: &Path, dst: &Path, staging: &Path, log: &Path) -> Result<()> {
    std::fs::rename(dst, backup)
        .map_err(|e| anyhow!("挪开旧版本（{}）失败：{}", dst.display(), e))?;
    if let Err(e) = std::fs::rename(staging, dst) {
        log_line(log, &format!("rename .new -> app 失败：{}", e));
        let _ = std::fs::rename(backup, dst);
        return Err(anyhow!("新版本就位（{}）失败：{}", dst.display(), e));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn run(cmd: &str, args: &[&Path], log: &Path) -> std::io::Result<std::process::ExitStatus> {
    let status = std::process::Command::new(cmd).args(args).status();
    if let Ok(s) = &status {
        log_line(log, &format!("{} -> {:?}", cmd, s.code()));
    }
    match status {
        Ok(s) if s.success() => Ok(s),
        Ok(s) => Err(std::io::Error::other(format!("{} 退出码 {:?}", cmd, s.code()))),
        Err(e) => Err(e),
    }
}

/// 这个位置能不能自我替换。
///
/// 换名需要的是「放 app 的那个目录」可写，而不是 app 自身。装在被 root 持有的目录里
/// 就换不动，而这件事必须在退出应用之前问清楚——退出了才发现，用户面对的就是
/// 「应用关了、更新也没发生」。这里用一个临时文件实测，比读权限位可靠（有 ACL、
/// SIP、只读卷等情况）。
#[cfg(target_os = "macos")]
fn can_replace(bundle: &Path) -> bool {
    let Some(parent) = bundle.parent() else { return false };
    let probe = parent.join(format!(".crab-replace-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// macOS 的升级流程：等旧进程退出 -> 挂载 -> 替换 -> 卸载 -> 拉起新版本
#[cfg(target_os = "macos")]
fn apply_update(dmg: &Path, pid: u32, app: &Path, log: &Path) {
    log_line(log, &format!("helper start dmg={} app={}", dmg.display(), app.display()));
    let exited = wait_for_exit(pid, 30_000);
    log_line(log, &format!("app exited={} pid={}", exited, pid));
    std::thread::sleep(std::time::Duration::from_millis(400));

    // 挂载点带纳秒：同一进程重试、或一次升级里换了安装包重来，都不会抢同一个目录
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let mount = std::env::temp_dir().join(format!("crab-update-mount-{}-{}", pid, nonce));
    let _ = std::fs::remove_dir_all(&mount);
    let mut result = Err(anyhow!("未完成安装"));

    for attempt in 0..2 {
        match mount_dmg(dmg, &mount).and_then(|_| {
            let src = find_app_in(&mount).ok_or_else(|| anyhow!("镜像里找不到 .app"))?;
            replace_app(&src, app, log)
        }) {
            Ok(()) => { result = Ok(()); break; }
            Err(e) => {
                log_line(log, &format!("attempt {} failed: {}", attempt + 1, e));
                detach(&mount);
                std::thread::sleep(std::time::Duration::from_millis(700));
            }
        }
    }
    detach(&mount);
    let _ = std::fs::remove_dir_all(&mount);
    log_line(log, &format!("install result: {:?}", result.as_ref().map(|_| "ok")));

    // 替换失败：把 dmg 挂出来让用户手动拖，同时把（已回滚的）旧版本重新拉起来。
    // 绝不能出现「应用被关掉、更新也没装上、屏幕上只剩一个镜像窗口」。
    if result.is_err() {
        let _ = std::process::Command::new("open").arg(dmg).spawn();
        relaunch(app, log);
        return;
    }

    relaunch(app, log);
}

/// 替换完之后把新版本拉起来。
///
/// 直接执行 `Contents/MacOS/<bin>` 比 `open` 可靠（LaunchServices 认识新 bundle 需要时间，
/// 而且刚被替换的 bundle 常被判定为「已在运行」而只激活不重启），但个别机器上直接执行
/// 会被系统拦住，所以两条路都试。可执行文件名从 `Contents/MacOS` 里现取，不写死。
#[cfg(target_os = "macos")]
fn relaunch(app: &Path, log: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let bin_dir = app.join("Contents").join("MacOS");
    let exe = std::fs::read_dir(&bin_dir)
        .ok()
        .and_then(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .find(|p| p.file_name().and_then(|n| n.to_str()) == Some("crab"))
                .or_else(|| {
                    std::fs::read_dir(&bin_dir).ok().and_then(|rd| {
                        rd.flatten().map(|e| e.path()).find(|p| {
                            p.is_file()
                                && std::fs::metadata(p)
                                    .map(|m| m.permissions().mode() & 0o111 != 0)
                                    .unwrap_or(false)
                        })
                    })
                })
        })
        .unwrap_or_else(|| bin_dir.join("crab"));

    for attempt in 0..4 {
        match std::process::Command::new(&exe).spawn() {
            Ok(mut child) => {
                std::thread::sleep(std::time::Duration::from_millis(2500));
                match child.try_wait() {
                    Ok(None) => {
                        log_line(log, &format!("relaunch ok pid={} attempt={}", child.id(), attempt));
                        return;
                    }
                    Ok(Some(s)) => {
                        log_line(log, &format!("relaunch exited code={:?} attempt={}", s.code(), attempt))
                    }
                    Err(e) => log_line(log, &format!("relaunch wait error: {} attempt={}", e, attempt)),
                }
            }
            Err(e) => log_line(log, &format!("relaunch spawn failed: {} attempt={}", e, attempt)),
        }
        std::thread::sleep(std::time::Duration::from_millis(1200));
    }

    log_line(log, "direct relaunch gave up, falling back to open");
    for attempt in 0..4 {
        match std::process::Command::new("open").arg(app).status() {
            Ok(s) if s.success() => {
                std::thread::sleep(std::time::Duration::from_millis(2500));
                log_line(log, &format!("open ok attempt={}", attempt));
                return;
            }
            Ok(s) => log_line(log, &format!("open code={:?} attempt={}", s.code(), attempt)),
            Err(e) => log_line(log, &format!("open failed: {} attempt={}", e, attempt)),
        }
        std::thread::sleep(std::time::Duration::from_millis(1200));
    }
    log_line(log, "relaunch gave up");
}

pub fn install(path: &Path, data_dir: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe()
            .map_err(|e| anyhow!("无法定位当前程序：{}", e))?
            .to_string_lossy()
            .to_string();
        return install_with_exe(path, data_dir, &exe);
    }
    #[cfg(target_os = "macos")]
    {
        // 能定位到自己所在的可写安装目录，就原地静默替换；
        // 跑在只读位置、或目录不可写时，退回挂载镜像让用户自己拖，并把原因说清楚。
        if let Some(app) = current_app_bundle() {
            if runs_from_disk_image(&app) {
                // 跑在只读/随机化位置上，替换了也不会被再次使用，交给用户先安装到位
                log_line(
                    &data_dir.join("update.log"),
                    &format!("运行在只读位置，跳过原地替换：{}", app.display()),
                );
            } else if !can_replace(&app) {
                // 还没退出就把坏消息返回给界面：应用保持运行，用户可以自己拖
                let folder = app
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let _ = std::process::Command::new("open").arg(path).spawn();
                return Err(anyhow!(
                    "当前安装位置无法自动替换（{}），已打开安装包，请把它拖进「应用程序」后重启 Crab",
                    folder
                ));
            } else if let Some(app_str) = app.to_str() {
                match install_with_exe(path, data_dir, app_str) {
                    Ok(()) => return Ok(()),
                    Err(e) => log_line(&data_dir.join("update.log"), &format!("静默升级失败，退回挂载：{}", e)),
                }
            }
        }
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| anyhow!("无法打开安装包：{}", e))?;
        return Ok(());
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = (path, data_dir);
        Err(anyhow!("当前平台不支持自动安装，请手动打开安装包"))
    }
}

/// 真正的安装动作；`exe` 单独传入便于测试时指向已安装的程序
#[cfg(target_os = "windows")]
fn install_with_exe(path: &Path, data_dir: &Path, exe: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // 助手是 GUI 进程，本来就没有控制台，加这个只是确保不会闪一下
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let setup = stage_setup(path)?;
    let helper = stage_helper(data_dir)?;
    let log = data_dir.join("update.log");
    log_line(
        &log,
        &format!(
            "install: setup={} helper={} exe={} pid={}",
            setup.display(),
            helper.display(),
            exe,
            std::process::id()
        ),
    );

    std::process::Command::new(&helper)
        .arg(HELPER_FLAG)
        .arg(&setup)
        .arg(std::process::id().to_string())
        .arg(exe)
        .arg(&log)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| anyhow!("无法启动升级助手：{}", e))?;
    Ok(())
}

/// macOS 的入口：和 Windows 同一套助手协议，只是参数里的目标换成 .app
#[cfg(target_os = "macos")]
fn install_with_exe(dmg: &Path, data_dir: &Path, app: &str) -> Result<()> {
    let setup = stage_setup(dmg)?;
    let helper = stage_helper(data_dir)?;
    let log = data_dir.join("update.log");
    log_line(
        &log,
        &format!(
            "install: setup={} helper={} app={} pid={}",
            setup.display(),
            helper.display(),
            app,
            std::process::id()
        ),
    );
    std::process::Command::new(&helper)
        .arg(HELPER_FLAG)
        .arg(&setup)
        .arg(std::process::id().to_string())
        .arg(app)
        .arg(&log)
        .spawn()
        .map_err(|e| anyhow!("无法启动升级助手：{}", e))?;
    Ok(())
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    /// 助手参数要按「标记 + 四条」解析，缺参数就当作普通启动
    #[test]
    fn helper_args_are_parsed() {
        let args: Vec<String> = [
            "C:\\Crab\\crab.exe",
            HELPER_FLAG,
            "C:\\t\\setup.exe",
            "4321",
            "C:\\Crab\\crab.exe",
            "C:\\d\\update.log",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (setup, pid, exe, log) = parse_helper_args(&args).expect("应该解析成功");
        assert_eq!(setup, PathBuf::from("C:\\t\\setup.exe"));
        assert_eq!(pid, 4321);
        assert_eq!(exe, PathBuf::from("C:\\Crab\\crab.exe"));
        assert_eq!(log, PathBuf::from("C:\\d\\update.log"));
    }

    #[test]
    fn missing_args_do_not_trigger_helper() {
        let short: Vec<String> = ["crab.exe", HELPER_FLAG, "only-one"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(parse_helper_args(&short).is_none());
        let plain: Vec<String> = ["crab.exe"].iter().map(|s| s.to_string()).collect();
        assert!(parse_helper_args(&plain).is_none());
    }

    /// 自己还活着时必须等到超时：提前返回会导致安装时撞文件锁
    #[test]
    fn wait_for_exit_times_out_on_live_process() {
        assert!(!wait_for_exit(std::process::id(), 150));
    }

    /// 进程号不存在时立刻返回，不用干等 30 秒
    #[test]
    fn wait_for_exit_returns_immediately_for_missing_pid() {
        let started = std::time::Instant::now();
        assert!(wait_for_exit(0x7FFF_FFF0, 5_000));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    /// 助手副本要落在数据目录，内容与原程序一致
    #[test]
    fn helper_copy_lands_in_data_dir() {
        let dir = std::env::temp_dir().join(format!("crab-helper-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let helper = stage_helper(&dir).unwrap();
        assert_eq!(helper.parent().unwrap(), dir.as_path());
        let me = std::fs::metadata(std::env::current_exe().unwrap()).unwrap().len();
        let copied = std::fs::metadata(&helper).unwrap().len();
        assert_eq!(me, copied);
        let _ = std::fs::remove_dir_all(&dir);
    }

}

#[cfg(all(test, target_os = "macos"))]
mod macos_tests {
    use super::*;
    use std::path::Path;

    /// 造一个最小可用的 .app：升级流程只关心 bundle 结构与可执行文件
    fn fake_app(dir: &Path, marker: &str) -> PathBuf {
        let bin = dir.join("Contents").join("MacOS");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(dir.join("Contents").join("Info.plist"), marker.as_bytes()).unwrap();
        std::fs::write(bin.join("crab"), marker.as_bytes()).unwrap();
        dir.to_path_buf()
    }

    /// `crab` 与 `Crab` 都可能在 bundle 名里，反推安装的 .app 不能大小写敏感地找路径
    #[test]
    fn app_bundle_is_derived_from_the_executable_path() {
        assert_eq!(
            app_bundle_of(Path::new("/Applications/Crab.app/Contents/MacOS/crab")).as_deref(),
            Some(Path::new("/Applications/Crab.app"))
        );
        // 助手模式下自身被复制到数据目录，这里没有 .app 可替换
        assert_eq!(
            app_bundle_of(Path::new("/Users/x/Library/Application Support/com.crab.notes/crab-update-helper")),
            None
        );
        assert!(runs_from_disk_image(Path::new("/Volumes/Crab/Crab.app")));
        // App Translocation：路径不以 /Volumes 开头，靠关键字才能认出来
        assert!(runs_from_disk_image(Path::new(
            "/private/var/folders/t_/abcd/T/AppTranslocation/6C1B-4E2A-9F01/d/Crab.app"
        )));
        assert!(!runs_from_disk_image(Path::new("/Applications/Crab.app")));
        assert!(!runs_from_disk_image(Path::new(
            "/Users/x/Library/Application Support/com.crab.notes/Crab.app"
        )));
    }

    /// 端到端：助手被拉起后走完「等旧进程退出 -> 挂载 -> 替换 -> 卸载 -> 重新拉起」
    ///
    /// 这是应用内升级真正跑起来的完整链路，任一环出问题用户都会看到 dmg 弹出来要自己拖。
    #[test]
    fn helper_applies_the_update_end_to_end() {
        let root = std::env::temp_dir().join(format!("crab-mac-e2e-{}", uuid::Uuid::new_v4()));
        let staging = root.join("staging");
        let installed = root.join("Crab.app");
        std::fs::create_dir_all(&staging).unwrap();

        // 新版本的可执行文件是真的能跑起来的脚本，用来验证「替换后确实拉起了新版本」
        let src = staging.join("Crab.app");
        std::fs::create_dir_all(src.join("Contents").join("MacOS")).unwrap();
        std::fs::write(
            src.join("Contents").join("MacOS").join("crab"),
            "#!/bin/sh\nsleep 6\n",
        )
        .unwrap();
        std::fs::set_permissions(
            src.join("Contents").join("MacOS").join("crab"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        std::fs::write(src.join("Contents").join("Info.plist"), b"new").unwrap();
        // 旧版本：同名文件，内容可区分
        fake_app(&installed, "old");

        let dmg = root.join("Crab.dmg");
        let status = std::process::Command::new("hdiutil")
            .args(["create", "-quiet", "-srcfolder"])
            .arg(&staging)
            .arg("-volname").arg("Crab")
            .arg(&dmg)
            .status()
            .unwrap();
        assert!(status.success(), "hdiutil create 失败，测试环境不支持");

        let log = root.join("update.log");
        // pid 用一个不存在的：助手不该干等旧进程
        apply_update(&dmg, 0x00FF_FFFE, &installed, &log);

        let text = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(
            std::fs::read_to_string(installed.join("Contents").join("MacOS").join("crab"))
                .unwrap()
                .contains("sleep"),
            "新版本没有替换到位\n日志：{}",
            text
        );
        assert!(text.contains("relaunch ok"), "没有成功拉起新版本\n日志：{}", text);
        assert!(
            !dir_exists(&root.join("Crab.app.old")) && !dir_exists(&root.join("Crab.app.new")),
            "替换完不该留下 .old / .new 残骸\n日志：{}",
            text
        );
        // 镜像必须卸干净：只看本次测试自己的挂载目录，不去匹配全局卷名
        let info = std::process::Command::new("hdiutil")
            .args(["info", "-plist"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();
        assert!(
            !info.contains(&root.display().to_string()),
            "升级完 dmg 还挂在本次的挂载点上"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    fn dir_exists(p: &Path) -> bool {
        std::fs::metadata(p).is_ok()
    }

    /// 真实走一遍：挂载 dmg -> 找到 .app -> 覆盖已安装的 .app
    #[test]
    fn dmg_is_mounted_and_app_swapped_in_place() {
        let root = std::env::temp_dir().join(format!("crab-mac-update-{}", uuid::Uuid::new_v4()));
        let staging = root.join("staging");
        let mount = root.join("mnt");
        let installed = root.join("Crab.app");
        std::fs::create_dir_all(&staging).unwrap();
        fake_app(&staging.join("Crab.app"), "new");
        fake_app(&installed, "old");

        let dmg = root.join("Crab.dmg");
        let status = std::process::Command::new("hdiutil")
            .args(["create", "-quiet", "-srcfolder"])
            .arg(&staging)
            .arg("-volname").arg("Crab")
            .arg(&dmg)
            .status()
            .unwrap();
        assert!(status.success(), "hdiutil create 失败，测试环境不支持");

        mount_dmg(&dmg, &mount).unwrap();
        let src = find_app_in(&mount).expect("镜像里要能找到 .app");
        let log = root.join("update.log");
        let swapped = replace_app(&src, &installed, &log);
        detach(&mount);

        assert!(swapped.is_ok(), "替换失败：{:?}", swapped.err());
        let bin = installed.join("Contents").join("MacOS").join("crab");
        assert_eq!(std::fs::read_to_string(&bin).unwrap(), "new", "新版本没写进去");
        assert!(!root.join("Crab.app.old").exists(), "替换成功后要清掉备份");
        assert!(!root.join("Crab.app.new").exists(), "暂存目录要一并清掉");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 替换失败时必须回滚：不能出现新旧版本都不在的真空状态
    #[test]
    fn failed_swap_restores_the_previous_version() {
        let root = std::env::temp_dir().join(format!("crab-mac-rollback-{}", uuid::Uuid::new_v4()));
        let installed = root.join("Crab.app");
        fake_app(&installed, "old");
        // 源不存在，ditto 一定失败
        let log = root.join("update.log");
        assert!(replace_app(&root.join("missing.app"), &installed, &log).is_err());
        assert_eq!(
            std::fs::read_to_string(installed.join("Contents").join("MacOS").join("crab")).unwrap(),
            "old",
            "替换失败后旧版本应当还在原位"
        );
        assert!(!root.join("Crab.app.old").exists(), "回滚后不留备份残骸");
        assert!(!root.join("Crab.app.new").exists(), "回滚后不留暂存残骸");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 已经退出的进程要立刻判定为「不在了」，不能干等 30 秒
    #[test]
    fn wait_for_exit_returns_fast_for_a_missing_pid() {
        let started = std::time::Instant::now();
        assert!(wait_for_exit(0x00FF_FFFF, 4_000));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        // 自己还活着时必须等到超时
        assert!(!wait_for_exit(std::process::id(), 150));
    }
}
#[cfg(test)]
mod http_tests {
    use super::*;

    /// `CRAB_UPDATE_URL` 是进程级的，而测试是并行跑的，凡是碰到清单地址都要持锁
    fn feed_guard() -> std::sync::MutexGuard<'static, ()> {
        static FEED: std::sync::Mutex<()> = std::sync::Mutex::new(());
        FEED.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 把「release 分支」摆成一个本地目录，用 file:// 走同一条下载路径。
    /// curl 的 file:// 与 https 走的是同一套参数，清单与安装包的推导逻辑因此是被真实覆盖的。
    struct Feed {
        dir: PathBuf,
        _guard: std::sync::MutexGuard<'static, ()>,
        previous: Option<String>,
    }

    impl Feed {
        fn write(version: &str, asset_body: &str) -> Feed {
            let dir = std::env::temp_dir().join(format!("crab-feed-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let guard = feed_guard();
            let previous = std::env::var(ENV_UPDATE_URL).ok();
            std::env::set_var(ENV_UPDATE_URL, format!("file://{}/latest.json", dir.display()));
            let feed = Feed { dir, _guard: guard, previous };
            std::fs::write(
                feed.dir.join("latest.json"),
                format!(r#"{{"version":"{}","notes":"说明","assets":{{"{}":{}}}}}"#, version, platform_key(), asset_body),
            )
            .unwrap();
            feed
        }

        /// 造一个带真实指纹的安装包，返回（文件名的路径, 指纹）
        fn installer(&self, name: &str, body: &[u8]) -> (PathBuf, String) {
            let path = self.dir.join(name);
            std::fs::write(&path, body).unwrap();
            let digest = sha256_of(&path).unwrap();
            (path, digest)
        }

        fn manifest_json(&self) -> String {
            std::fs::read_to_string(self.dir.join("latest.json")).unwrap()
        }
    }

    impl Drop for Feed {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(v) => std::env::set_var(ENV_UPDATE_URL, v),
                None => std::env::remove_var(ENV_UPDATE_URL),
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn settings() -> Settings {
        Settings::default()
    }

    fn data_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("crab-update-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 安装包地址跟着清单地址走：换成测试目录时不必再改代码里的仓库常量
    #[test]
    fn asset_url_follows_the_manifest_directory() {
        let feed = Feed::write("9.9.9", r#"{"file":"Crab.dmg","size":4}"#);
        assert_eq!(asset_url("Crab.dmg"), format!("file://{}/Crab.dmg", feed.dir.display()));
        assert!(manifest_url().ends_with("/latest.json"));
    }

    /// 官方仓库地址要能推出 Gitea 的 raw 路由，并且去掉 .git 后缀
    #[test]
    fn production_urls_point_at_the_release_branch() {
        assert_eq!(
            raw_url("latest.json"),
            "https://git.unissense.tech/mula/nex_crab/raw/branch/release/latest.json"
        );
    }

    /// 检查更新只取清单，并把这份清单留在本地供安装时核对
    ///
    /// 一次只能有一个 Feed 存活：清单地址是进程级的，两个 Feed 会互相抢同一份覆盖。
    #[test]
    fn check_reads_only_the_manifest_and_caches_it() {
        let dir = data_dir();
        let written = {
            let feed = Feed::write("9.9.9", r#"{"file":"Crab_9.9.9.dmg","size":4}"#);
            let info = check(&settings(), &dir).expect("检查更新应当成功");
            assert!(info.has_update, "9.9.9 相对本机版本一定有更新");
            assert_eq!(info.latest, "9.9.9");
            assert_eq!(info.notes, "说明");
            assert_eq!(info.asset, "Crab_9.9.9.dmg");
            assert_eq!(info.size, 4);
            feed.manifest_json()
        };
        assert_eq!(std::fs::read_to_string(manifest_path(&dir)).unwrap(), written);

        // 版本低于本机时不该提示更新
        {
            let _feed = Feed::write("0.0.1", r#"{"file":"x.dmg","size":1}"#);
            let dir2 = data_dir();
            assert!(!check(&settings(), &dir2).unwrap().has_update);
            let _ = std::fs::remove_dir_all(dir2);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 地址不可达时报错清楚，并且不留下半截清单
    #[test]
    fn unreachable_feed_reports_clearly() {
        let _guard = feed_guard();
        let previous = std::env::var(ENV_UPDATE_URL).ok();
        let missing = std::env::temp_dir().join(format!("crab-gone-{}", uuid::Uuid::new_v4()));
        std::env::set_var(ENV_UPDATE_URL, format!("file://{}/latest.json", missing.display()));
        let dir = data_dir();
        let err = check(&settings(), &dir).unwrap_err().to_string();
        assert!(err.contains("发布清单"), "错误信息应当说明是清单取不到：{}", err);
        assert!(!manifest_path(&dir).exists());
        match previous {
            Some(v) => std::env::set_var(ENV_UPDATE_URL, v),
            None => std::env::remove_var(ENV_UPDATE_URL),
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 清单里的指纹对不上时必须拒绝，否则装的是被换过的包
    #[test]
    fn sha256_mismatch_is_rejected() {
        let feed = Feed::write("9.9.9", r#"{"file":"a.dmg","size":4}"#);
        let (path, digest) = feed.installer("a.dmg", b"data");
        assert!(verify_artifact(&path, 4, &digest).is_ok());
        let wrong = "0".repeat(64);
        let err = verify_artifact(&path, 4, &wrong).unwrap_err();
        assert!(err.contains("指纹不符"), "{:?}", err);
        // 大小不符同样拒绝，且发生在读文件之前
        let err = verify_artifact(&path, 4_096, &wrong).unwrap_err();
        assert!(err.contains("大小不符"), "{:?}", err);
    }

    /// 老清单没有指纹字段：退化成只比大小；指纹写错格式也当作没有
    #[test]
    fn missing_or_malformed_sha256_falls_back_to_size() {
        let feed = Feed::write("9.9.9", r#"{"file":"a.dmg","size":4}"#);
        let (path, _) = feed.installer("a.dmg", b"data");
        assert!(verify_artifact(&path, 4, "").is_ok(), "无指纹时按大小放行");
        assert!(verify_artifact(&path, 0, "not-hex").is_ok(), "非法指纹不参与比对");
        assert!(verify_artifact(&path, 5, "").is_err(), "大小仍要比对");
        assert!(!is_sha256_hex(&"0".repeat(63)));
        assert!(is_sha256_hex(&"0".repeat(64)));
    }

    /// 下载安装包：落地、校验、并把别的安装包清掉
    #[test]
    fn download_asset_fetches_verifies_and_prunes() {
        let feed = Feed::write("9.9.9", r#"{"file":"Crab_new.dmg","size":4}"#);
        let (path, digest) = feed.installer("Crab_new.dmg", b"data");
        std::fs::write(
            feed.dir.join("latest.json"),
            format!(
                r#"{{"version":"9.9.9","notes":"","assets":{{"{}":{{"file":"Crab_new.dmg","size":4,"sha256":"{}"}}}}}}"#,
                platform_key(),
                digest
            ),
        )
        .unwrap();
        let _ = path;

        let dir = data_dir();
        let cache = update_dir(&dir);
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("Crab_old.dmg"), b"stale").unwrap();

        let got = download_asset(&settings(), &dir, "Crab_new.dmg").expect("下载应当成功");
        assert_eq!(got, cache.join("Crab_new.dmg"));
        assert_eq!(std::fs::read(&got).unwrap(), b"data");
        assert!(!cache.join("Crab_old.dmg").exists(), "旧安装包应当被清掉");

        let _ = std::fs::remove_dir_all(dir);
    }

    /// 指纹不符时不要留下这个包：否则下一次会把它当成已经下好的可用文件
    #[test]
    fn download_asset_discards_a_package_that_fails_verification() {
        let feed = Feed::write("9.9.9", r#"{"file":"bad.dmg","size":4,"sha256":"deadbeef"}"#);
        feed.installer("bad.dmg", b"data");
        // 十六进制但长度不对的指纹会被当成"没有指纹"，这里用真 64 位错值
        std::fs::write(
            feed.dir.join("latest.json"),
            format!(
                r#"{{"version":"9.9.9","notes":"","assets":{{"{}":{{"file":"bad.dmg","size":4,"sha256":"{}"}}}}}}"#,
                platform_key(),
                "f".repeat(64)
            ),
        )
        .unwrap();

        let dir = data_dir();
        let err = download_asset(&settings(), &dir, "bad.dmg").unwrap_err().to_string();
        assert!(err.contains("校验安装包失败"), "{:?}", err);
        assert!(!update_dir(&dir).join("bad.dmg").exists(), "校验失败的包不该留在缓存里");

        let _ = std::fs::remove_dir_all(dir);
    }

    /// 已经下好且指纹对得上的包直接复用，别让用户重下一遍十几 MB
    #[test]
    fn download_asset_reuses_a_verified_local_file() {
        let body = b"already downloaded".to_vec();
        let probe = Feed::write("9.9.9", r#"{"file":"x.dmg","size":1}"#);
        let (_, digest) = probe.installer("x.dmg", &body);
        let manifest = format!(
            r#"{{"version":"9.9.9","notes":"","assets":{{"{}":{{"file":"x.dmg","size":{},"sha256":"{}"}}}}}}"#,
            platform_key(),
            body.len(),
            digest
        );
        drop(probe);

        let feed = Feed::write("9.9.9", "{}");
        std::fs::write(feed.dir.join("latest.json"), &manifest).unwrap();

        let dir = data_dir();
        let cache = update_dir(&dir);
        std::fs::create_dir_all(&cache).unwrap();
        let local = cache.join("x.dmg");
        std::fs::write(&local, &body).unwrap();

        // 源目录里删掉安装包：复用本地文件时不需要再碰网络
        let _ = std::fs::remove_file(feed.dir.join("x.dmg"));
        assert_eq!(download_asset(&settings(), &dir, "x.dmg").unwrap(), local);

        // 本地文件被改动过就重新下载
        std::fs::write(&local, b"tampered!!").unwrap();
        std::fs::write(feed.dir.join("x.dmg"), &body).unwrap();
        let got = download_asset(&settings(), &dir, "x.dmg").unwrap();
        assert_eq!(std::fs::read(&got).unwrap(), body, "被改动的本地包必须重新下载");

        let _ = std::fs::remove_dir_all(dir);
    }

    /// 清单名字来自远端，穿越路径不能带进下载目标
    #[test]
    fn installer_names_are_sanitized() {
        let _feed = Feed::write("9.9.9", r#"{"file":"x.dmg","size":1}"#);
        let dir = data_dir();
        for name in ["../../etc/passwd", "a/b.dmg", "a\\b.dmg", "  "] {
            assert!(
                download_asset(&settings(), &dir, name).is_err(),
                "不该接受 {:?}",
                name
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 启动自查和用户点按钮可能同时下载同一个包，必须排队而不是互相覆盖
    #[test]
    fn concurrent_downloads_serialise() {
        let feed = Feed::write("9.9.9", r#"{"file":"race.dmg","size":4}"#);
        let (path, digest) = feed.installer("race.dmg", b"data");
        std::fs::write(
            feed.dir.join("latest.json"),
            format!(
                r#"{{"version":"9.9.9","notes":"","assets":{{"{}":{{"file":"race.dmg","size":4,"sha256":"{}"}}}}}}"#,
                platform_key(),
                digest
            ),
        )
        .unwrap();
        drop(path);

        let dir = data_dir();
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let d = dir.clone();
                std::thread::spawn(move || download_asset(&Settings::default(), &d, "race.dmg"))
            })
            .collect();
        for h in handles {
            let got = h.join().unwrap().expect("并发下载应当全部成功");
            assert_eq!(std::fs::read(&got).unwrap(), b"data", "并发下载不该互相写坏同一个文件");
        }

        let _ = std::fs::remove_dir_all(dir);
    }

    /// 私有发布仓库才带令牌，且不能把令牌写进日志或落到非 http 地址上
    #[test]
    fn credentials_are_escaped_and_scoped() {
        let mut s = Settings::default();
        assert_eq!(with_credentials("https://host/a.json", &s), "https://host/a.json");
        s.git_user = "me".into();
        s.git_token = "a/b:c".into();
        assert_eq!(
            with_credentials("https://host/a.json", &s),
            format!("https://{}@host/a.json", http_credentials(&s).unwrap())
        );
        assert_eq!(http_credentials(&s).unwrap(), "me:a%2Fb%3Ac", "令牌里的保留字符要转义");
        assert_eq!(with_credentials("file:///tmp/a.json", &s), "file:///tmp/a.json");
    }

    /// 安装链路里不该出现脚本解释器——安全软件拦的就是「生成 .bat/.ps1 再交给解释器跑」。
    /// 唯一的例外是 Windows 下载用的 Invoke-WebRequest：那是系统自带的 HTTP 客户端，
    /// 不碰安装。文件是整份读进来查的，所以在 mac 上跑也覆盖到了 Windows 的代码分支。
    #[test]
    fn no_script_interpreter_outside_the_download() {
        let src = include_str!("updater.rs");
        let code: String = src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let outside_download = match code.find("fn download(") {
            Some(start) => {
                let end = code[start..].find("\n}\n").map(|e| start + e).unwrap_or(code.len());
                format!("{}{}", &code[..start], &code[end..])
            }
            None => code.clone(),
        };
        assert!(outside_download.contains("fn download("), "下载函数要能被定位，否则这个断言是空的");
        let ps = ["power", "shell"].concat();
        assert!(!outside_download.to_lowercase().contains(&ps), "安装链路里还有解释器残留");
        for token in [
            [".", "ps1"].concat(),
            [".", "bat"].concat(),
            ["Encoded", "Command"].concat(),
            ["helper", "_script"].concat(),
        ] {
            assert!(!code.contains(&token), "还有脚本生成逻辑残留：{}", token);
        }
    }

    /// 更新链路里不该再出现 git：没有 git 的机器也要能自升级
    #[test]
    fn no_git_left_in_the_update_path() {
        let src = include_str!("updater.rs");
        let code: String = src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for token in [
            ["run", "_git"].concat(),
            ["clone", "_cache"].concat(),
            ["shallow", ".lock"].concat(),
            ["auth", "_url"].concat(),
        ] {
            assert!(!code.contains(&token), "升级通道里还留着 git：{}", token);
        }
    }
    /// 老通道留下的 git 工作区要在启动时清掉，但别误删还在用的安装包与清单
    #[test]
    fn legacy_git_cache_is_cleaned_up() {
        let dir = data_dir();
        let cache = update_dir(&dir);
        std::fs::create_dir_all(cache.join(".git").join("objects")).unwrap();
        std::fs::write(cache.join(".git").join("config"), b"[core]").unwrap();
        std::fs::write(cache.join("README.md"), b"release branch").unwrap();
        std::fs::write(cache.join("Crab_1.2.3.dmg"), b"keep me").unwrap();

        cleanup_legacy_cache(&dir);
        assert!(!cache.join(".git").exists(), "整条分支的历史该被清掉");
        assert!(!cache.join("README.md").exists(), "工作区带下来的 README 也该清掉");
        assert_eq!(std::fs::read(cache.join("Crab_1.2.3.dmg")).unwrap(), b"keep me");

        // 没有遗留物时重复调用不该出错，也不该动更新目录
        cleanup_legacy_cache(&dir);
        assert!(cache.join("Crab_1.2.3.dmg").exists());
        // 目录压根不存在（从没检查过更新）时同样安静
        cleanup_legacy_cache(&dir.join("never-used"));

        let _ = std::fs::remove_dir_all(dir);
    }

    /// 发布后拿生产地址真跑一次：raw 路由是对的、清单读得到、
    /// 当前平台的包下得下来且指纹对得上。
    ///
    /// 整套用例里只有这条要真网络、还要搬十几 MB，所以默认不参与 `cargo test`：
    /// `cargo test --lib updater::http_tests::live_feed_smoke -- --ignored --nocapture`
    /// 其余覆盖都用 file:// 指向本地目录，走的是同一条代码路径。
    #[test]
    #[ignore = "要联网并下载整个安装包；发布后手动跑一次"]
    fn live_feed_smoke() {
        let _guard = feed_guard();
        let previous = std::env::var(ENV_UPDATE_URL).ok();
        std::env::remove_var(ENV_UPDATE_URL);
        let dir = data_dir();
        let info = check(&settings(), &dir).expect("生产 latest.json 要能读到");
        println!("current={} latest={} asset={} size={}", info.current, info.latest, info.asset, info.size);
        assert!(!info.asset.is_empty(), "生产清单要给出当前平台的安装包");
        assert!(info.size > 1_000_000, "清单里的安装包大小没解析出来：{}", info.size);
        let path = download_asset(&settings(), &dir, &info.asset).expect("生产安装包要能下载并通过校验");
        println!("downloaded {} bytes", std::fs::metadata(&path).unwrap().len());
        let _ = std::fs::remove_dir_all(dir);
        match previous { Some(v) => std::env::set_var(ENV_UPDATE_URL, v), None => std::env::remove_var(ENV_UPDATE_URL) }
    }
}
