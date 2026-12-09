//! 应用内升级：把安装包与 `latest.json` 清单放在仓库的 release 分支上，
//! 客户端用同一套 git 通道拉取，无需额外的发布服务器。

use crate::models::{Settings, UpdateInfo};
use crate::sync::{auth_url, run_git};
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

/// 更新缓存目录同时只允许一个 git 在动。
///
/// 启动自查和用户点「检查更新」都是 async 命令，两个 `git fetch --depth 1`
/// 撞在同一个仓库上，被中途杀掉的那个会把 `shallow.lock` 留在 `.git` 里，
/// 之后每一次检查更新都失败——而且报错要等到下次启动才看得到，很难联想到原因。
static UPDATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 清掉缓存仓库里的 git 残锁。缓存目录是可以随手重建的clone，
/// 这些锁文件没有任何保留价值。
fn clear_stale_locks(dir: &Path) {
    let git = dir.join(".git");
    if !git.is_dir() { return; }
    for name in ["shallow.lock", "index.lock", "HEAD.lock"] {
        let _ = std::fs::remove_file(git.join(name));
    }
    // refs 下也可能留锁（packed-refs.lock、refs/heads/*.lock）
    let _ = std::fs::remove_file(git.join("packed-refs.lock"));
    if let Ok(entries) = std::fs::read_dir(git.join("refs")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Ok(sub) = std::fs::read_dir(&path) {
                    for s in sub.flatten() {
                        if s.path().extension().and_then(|e| e.to_str()) == Some("lock") {
                            let _ = std::fs::remove_file(s.path());
                        }
                    }
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("lock") {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// 缓存仓库被用坏（残锁、shallow 状态损坏）时的兜底：整个目录重建。
/// 安装包本身是 release 分支里的跟踪文件，重建后会跟着 checkout 回来。
fn rebuild_cache(dir: &Path, url: &str) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(anyhow!("无法清理更新缓存：{}", e)),
    }
    clone_cache(dir, url)
}

fn clone_cache(dir: &Path, url: &str) -> Result<()> {
    if let Some(parent) = dir.parent() { std::fs::create_dir_all(parent)?; }
    std::fs::create_dir_all(dir)?;
    let dir_arg = dir.to_string_lossy().to_string();
    run_git(None, &["clone", "--depth", "1", "--branch", RELEASE_BRANCH, "--", url, dir_arg.as_str()])?;
    Ok(())
}

/// 把 release 分支拉到本地缓存目录
fn refresh(dir: &Path, url: &str) -> Result<()> {
    // 持锁的线程 panic 时（git 调用本身不会 panic，保险起见）继续往下走
    let _guard = UPDATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if dir.join(".git").exists() {
        let _ = run_git(Some(dir), &["remote", "set-url", "origin", url]);
        clear_stale_locks(dir);
        if let Err(e) = run_git(Some(dir), &["fetch", "--depth", "1", "origin", RELEASE_BRANCH]) {
            // 上一次 fetch 被打断时 shallow 状态可能已经坏掉，清掉再试一次
            let _ = std::fs::remove_file(dir.join(".git").join("shallow"));
            if run_git(Some(dir), &["fetch", "--depth", "1", "origin", RELEASE_BRANCH]).is_err() {
                log_update(dir, &format!("更新缓存不可用，重建：{}", e));
                return rebuild_cache(dir, url);
            }
        }
        run_git(Some(dir), &["reset", "--hard", "FETCH_HEAD"])?;
        return Ok(());
    }
    clone_cache(dir, url)
}

/// 更新过程的排障日志：与 Windows 升级助手共用数据目录里的 update.log
fn log_update(dir: &Path, msg: &str) {
    let Some(parent) = dir.parent() else { return };
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(parent.join("update.log")) {
        let _ = writeln!(f, "{} updater: {}", chrono::Utc::now().to_rfc3339(), msg);
    }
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
        // 清单可能指向新提交的文件，重新拉一次；失败时交给 refresh 自行重建缓存
        let _ = refresh(&dir, &auth_url(RELEASE_REPO, settings));
    }
    if !path.exists() {
        return Err(anyhow!("安装包不存在：{}", file));
    }
    Ok(path)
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
mod cache_tests {
    use super::*;
    use crate::sync::run_git;

    /// 造一个带 release 分支的裸仓库，代替官方发布仓库
    fn fake_release_repo(root: &Path) -> PathBuf {
        let bare = root.join("release.git");
        let work = root.join("release-work");
        std::fs::create_dir_all(&work).unwrap();
        run_git(None, &["init", "--bare", bare.to_str().unwrap()]).unwrap();
        run_git(Some(&work), &["init", "-b", "release"]).unwrap();
        run_git(Some(&work), &["remote", "add", "origin", bare.to_str().unwrap()]).unwrap();
        run_git(Some(&work), &["config", "user.email", "t@example.com"]).unwrap();
        run_git(Some(&work), &["config", "user.name", "t"]).unwrap();
        std::fs::write(work.join("latest.json"), "{\"version\":\"9.9.9\",\"notes\":\"\",\"assets\":{}}").unwrap();
        run_git(Some(&work), &["add", "-A"]).unwrap();
        run_git(Some(&work), &["commit", "-m", "release v9.9.9"]).unwrap();
        run_git(Some(&work), &["push", "origin", "release"]).unwrap();
        bare
    }

    /// 上一次 fetch 被中途杀掉时留下的 shallow.lock，会让之后每一次检查更新都失败
    #[test]
    fn refresh_recovers_from_a_stale_shallow_lock() {
        let root = std::env::temp_dir().join(format!("crab-update-lock-{}", uuid::Uuid::new_v4()));
        let url = fake_release_repo(&root);
        let cache = root.join("data").join("updates");

        refresh(&cache, &url.to_string_lossy()).unwrap();
        assert!(cache.join("latest.json").exists(), "首次拉取就要拿到清单");

        let lock = cache.join(".git").join("shallow.lock");
        std::fs::write(&lock, "deadbeefdeadbeef").unwrap();
        let err = refresh(&cache, &url.to_string_lossy());
        assert!(err.is_ok(), "残锁没被清掉：{:?}", err.err());
        assert!(!lock.exists(), "清掉的残锁不该被重新创建");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 缓存目录被用坏时整个重建，重建完清单要能读出来
    #[test]
    fn refresh_rebuilds_a_broken_cache() {
        let root = std::env::temp_dir().join(format!("crab-update-build-{}", uuid::Uuid::new_v4()));
        let url = fake_release_repo(&root);
        let cache = root.join("data").join("updates");
        let dir = url.to_string_lossy().to_string();

        rebuild_cache(&cache, &dir).unwrap();
        let raw = std::fs::read_to_string(cache.join("latest.json")).unwrap();
        assert!(raw.contains("9.9.9"), "重建后清单不对：{}", raw);

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 两个更新检查并发时，后到的必须等前一个跑完：同一个仓库上跑两个 git 是残锁的来源
    #[test]
    fn concurrent_refresh_does_not_racy_fetch() {
        let root = std::env::temp_dir().join(format!("crab-update-race-{}", uuid::Uuid::new_v4()));
        let url = fake_release_repo(&root).to_string_lossy().to_string();
        let cache = root.join("data").join("updates");
        refresh(&cache, &url).unwrap();

        let handles: Vec<_> = (0..4)
            .map(|_| {
                let u = url.clone();
                let c = cache.clone();
                std::thread::spawn(move || refresh(&c, &u))
            })
            .collect();
        for h in handles {
            assert!(h.join().unwrap().is_ok(), "并发检查更新应当排队而不是互相打断");
        }
        assert!(cache.join("latest.json").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
