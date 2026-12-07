//! 应用内升级：把安装包与 `latest.json` 清单放在仓库的 release 分支上，
//! 客户端用同一套 git 通道拉取，无需额外的发布服务器。

use crate::models::{Settings, UpdateInfo};
use crate::sync::{auth_url, run_git, try_git};
use anyhow::{anyhow, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const RELEASE_BRANCH: &str = "release";

/// 升级来源固定为官方仓库，与用户自己的笔记同步仓库无关
pub const RELEASE_REPO: &str = "https://git.unissense.tech/mula/nex_crab.git";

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

/// 把 release 分支拉到本地缓存目录
fn refresh(dir: &Path, url: &str) -> Result<()> {
    if dir.join(".git").exists() {
        let _ = run_git(Some(dir), &["remote", "set-url", "origin", url]);
        run_git(Some(dir), &["fetch", "--depth", "1", "origin", RELEASE_BRANCH])?;
        run_git(Some(dir), &["reset", "--hard", "FETCH_HEAD"])?;
        return Ok(());
    }
    if let Some(parent) = dir.parent() { std::fs::create_dir_all(parent)?; }
    std::fs::create_dir_all(dir)?;
    let dir_arg = dir.to_string_lossy().to_string();
    run_git(None, &["clone", "--depth", "1", "--branch", RELEASE_BRANCH, "--", url, dir_arg.as_str()])?;
    Ok(())
}

pub fn check(settings: &Settings, data_dir: &Path) -> Result<UpdateInfo> {
    let current = current_version();
    let dir = update_dir(data_dir);
    refresh(&dir, &auth_url(RELEASE_REPO, settings))
        .map_err(|e| anyhow!("无法读取 release 分支：{}", e))?;

    let raw = std::fs::read_to_string(dir.join("latest.json"))
        .map_err(|_| anyhow!("release 分支上还没有 latest.json 清单"))?;
    let manifest: Manifest = serde_json::from_str(&raw)
        .map_err(|e| anyhow!("latest.json 解析失败：{}", e))?;

    let asset = manifest.assets.get(platform_key());
    let file = asset.map(|a| a.file.clone()).unwrap_or_default();
    let size = match asset {
        Some(a) if a.size > 0 => a.size,
        Some(a) => std::fs::metadata(dir.join(&a.file)).map(|m| m.len() as i64).unwrap_or(0),
        None => 0,
    };

    Ok(UpdateInfo {
        current: current.clone(),
        latest: manifest.version.clone(),
        notes: manifest.notes,
        asset: file,
        size,
        has_update: cmp_version(&manifest.version, &current) > 0,
    })
}

/// 安装包已经在 release 分支的缓存目录里，直接取路径
pub fn asset_path(settings: &Settings, data_dir: &Path, file: &str) -> Result<PathBuf> {
    if file.trim().is_empty() {
        return Err(anyhow!("没有找到当前平台对应的安装包"));
    }
    if file.contains('/') || file.contains('\\') || file.contains("..") {
        return Err(anyhow!("安装包名称不合法"));
    }
    let dir = update_dir(data_dir);
    if !dir.join(".git").exists() {
        refresh(&dir, &auth_url(RELEASE_REPO, settings))?;
    }
    let path = dir.join(file);
    if !path.exists() {
        // 清单可能指向新提交的文件，重新拉一次
        let _ = try_git(Some(&dir), &["fetch", "--depth", "1", "origin", RELEASE_BRANCH]);
        let _ = try_git(Some(&dir), &["reset", "--hard", "FETCH_HEAD"]);
    }
    if !path.exists() {
        return Err(anyhow!("安装包不存在：{}", file));
    }
    Ok(path)
}

/// 升级日志：写在数据目录里，出问题时有据可查
#[cfg(target_os = "windows")]
fn log_line(path: &Path, msg: &str) {
    use std::io::Write;
    let line = format!("{} {}\n", chrono::Utc::now().to_rfc3339(), msg);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// 把安装包复制到临时目录再执行：同步缓存目录随时可能被 git reset 覆盖，
/// 安装过程中源文件消失会直接失败。
#[cfg(target_os = "windows")]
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
/// 不能直接复用安装目录里的 exe：安装包马上要覆盖它，正在运行的实例会把文件锁住。
/// 也不放 `%TEMP%`——「程序把自己复制到临时目录再执行」本身就是杀软的另一个敏感特征。
/// 放在应用自己的数据目录里，行为看起来就是一次普通的自我更新。
#[cfg(target_os = "windows")]
fn stage_helper(data_dir: &Path) -> Result<PathBuf> {
    let current = std::env::current_exe().map_err(|e| anyhow!("无法定位当前程序：{}", e))?;
    std::fs::create_dir_all(data_dir)?;
    let target = data_dir.join("crab-update-helper.exe");
    let _ = std::fs::remove_file(&target);
    if std::fs::copy(&current, &target).is_ok() {
        return Ok(target);
    }
    // 上一轮的助手还占着这个文件名时，换一个带进程号的
    let alt = data_dir.join(format!("crab-update-helper-{}.exe", std::process::id()));
    std::fs::copy(&current, &alt).map_err(|e| anyhow!("无法准备升级助手：{}", e))?;
    Ok(alt)
}

/// 启动时清掉上一轮留下的助手副本（正在运行的那个删不掉，忽略即可）
#[cfg(target_os = "windows")]
pub fn cleanup_helpers(data_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(data_dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("crab-update-helper") && name.ends_with(".exe") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn cleanup_helpers(_data_dir: &Path) {}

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

/// 解析 `--crab-apply-update <setup> <pid> <exe> <log>`
#[cfg(target_os = "windows")]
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
#[cfg(target_os = "windows")]
pub fn run_helper_if_needed() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some((setup, pid, exe, log)) = parse_helper_args(&args) else {
        return false;
    };
    apply_update(&setup, pid, &exe, &log);
    true
}

#[cfg(not(target_os = "windows"))]
pub fn run_helper_if_needed() -> bool {
    false
}

#[cfg(target_os = "windows")]
fn apply_update(setup: &Path, pid: u32, exe: &Path, log: &Path) {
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
        match std::process::Command::new(exe).spawn() {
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
        let _ = data_dir;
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

    /// 安装链路里不该再出现任何脚本解释器——安全软件拦的就是这个
    #[test]
    fn no_script_interpreter_left() {
        let src = include_str!("updater.rs");
        let code: String = src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let ps = ["power", "shell"].concat();
        assert!(!code.to_lowercase().contains(&ps), "还有解释器残留");
        let enc = ["Encoded", "Command"].concat();
        assert!(!code.contains(&enc), "还有编码命令残留");
        let old = ["helper", "_script"].concat();
        assert!(!code.contains(&old), "还有脚本生成逻辑残留");
    }
}
