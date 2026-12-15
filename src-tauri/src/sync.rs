use crate::db::Db;
use crate::markdown::{parse_frontmatter, safe_filename, serialize_note};
use crate::models::{Frontmatter, Settings, SyncConfig, SyncStatus};
use anyhow::{anyhow, Result};
use chrono::Utc;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 判定一个 git 可执行文件是否真的可用：必须能正常输出 `git version ...`
fn probe_git(path: &str) -> bool {
    let mut cmd = Command::new(path);
    cmd.arg("--version");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let ok = match cmd.output() {
        Ok(out) => {
            let good = out.status.success() && String::from_utf8_lossy(&out.stdout).contains("git version");
            if !good {
                log_line(&format!(
                    "[probe] {} -> {:?} out={:?} err={:?}",
                    path,
                    out.status.code(),
                    String::from_utf8_lossy(&out.stdout).trim(),
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            good
        }
        Err(e) => {
            log_line(&format!("[probe] {} -> 无法启动：{}", path, e));
            false
        }
    };
    ok
}

fn log_line(line: &str) {
    if let Ok(log_path) = std::env::var("CRAB_GIT_LOG") {
        if !log_path.trim().is_empty() {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
                let _ = f.write_all(format!("[{}] {}\n", Utc::now().to_rfc3339(), line).as_bytes());
            }
        }
    }
}

/// macOS 的 `/usr/bin/git` 是个转发器：命令行开发者工具没装时，只要 exec 它，
/// macOS 就会弹出「安装命令行开发者工具」的系统对话框。探测阶段不该出声——
/// 用户只是打开了一次设置页，凭什么弹一个要他装几百 MB 东西的框。
/// 所以先用 xcode-select 问一句，没装就别碰那个转发器。
#[cfg(target_os = "macos")]
fn apple_git_shim_usable() -> bool {
    if let Some(dir) = std::env::var_os("DEVELOPER_DIR") {
        return Path::new(&dir).join("usr/bin/git").is_file();
    }
    matches!(Command::new("xcode-select").arg("-p").output(), Ok(out) if out.status.success())
}

// 唯一的调用点在 git_candidates 里 `#[cfg(not(target_os = "windows"))]` 那个分支上，
// 所以 Windows 上连这个函数都不需要存在
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn apple_git_shim_usable() -> bool {
    true
}

/// 依次尝试的候选 git 路径：先看标准安装目录（最可靠），最后才回退到 PATH。
fn git_candidates() -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    if let Ok(p) = std::env::var("CRAB_GIT") {
        let p = p.trim().to_string();
        if !p.is_empty() { list.push(p); }
    }
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Ok(pf) = std::env::var(var) {
            if !pf.trim().is_empty() { list.push(format!(r"{}\Git\cmd\git.exe", pf)); }
        }
    }
    list.push(r"C:\Program Files\Git\cmd\git.exe".to_string());
    list.push(r"C:\Program Files (x86)\Git\cmd\git.exe".to_string());
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            list.push(format!(r"{}\Programs\Git\cmd\git.exe", local));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        // 系统/CLT 那份放最前，但只在它真的可用时，否则一探测就弹系统对话框
        if apple_git_shim_usable() {
            list.push("/usr/bin/git".to_string());
        }
        list.push("/usr/local/bin/git".to_string());
        list.push("/opt/homebrew/bin/git".to_string());
    }
    list.push("git".to_string());
    list
}

static GIT_CACHE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// 丢弃缓存的 git 路径，下次调用重新探测
pub(crate) fn forget_git() {
    if let Ok(mut guard) = GIT_CACHE.lock() { *guard = None; }
}

/// 解析可用的 git：缓存命中的路径每次都会复验，失效时重新解析（自愈）。
/// 找不到就是 None，调用方据此给出「装一个 git」的入口。
pub(crate) fn resolve_git() -> Option<String> {
    if let Ok(guard) = GIT_CACHE.lock() {
        if let Some(p) = guard.as_ref() {
            if probe_git(p) { return Some(p.clone()); }
        }
    }
    let found = git_candidates().into_iter().find(|c| probe_git(c));
    if let Ok(mut guard) = GIT_CACHE.lock() { *guard = found.clone(); }
    found
}

fn git_program() -> String {
    // 兜底给一个 "git"：真不可用时 run_git 照旧失败，并带上 git 自己的报错
    resolve_git().unwrap_or_else(|| "git".to_string())
}

fn spawn_git(program: &str, dir: Option<&Path>, args: &[&str]) -> Result<std::process::Output> {
    let mut cmd = Command::new(program);
    if let Some(d) = dir { cmd.current_dir(d); }
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output().map_err(|e| anyhow!("无法执行 git：{}", e))
}

fn log_git(dir: Option<&Path>, program: &str, args: &[&str], out: &std::process::Output) {
    log_line(&format!(
        "cwd={:?} {} {} -> {:?}\n  out: {}\n  err: {}",
        dir.map(|d| d.display().to_string()),
        program,
        args.join(" "),
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).trim(),
        String::from_utf8_lossy(&out.stderr).trim(),
    ));
}

pub(crate) fn run_git(dir: Option<&Path>, args: &[&str]) -> Result<String> {
    const ATTEMPTS: u64 = 4;
    let mut last_out: Option<std::process::Output> = None;
    let mut last_spawn_err: Option<String> = None;

    for attempt in 0..ATTEMPTS {
        let program = git_program();
        let out = match spawn_git(&program, dir, args) {
            Ok(out) => out,
            Err(e) => {
                // 进程压根没起来（被杀软/系统瞬时拦截），重新探测 git 后重试
                last_spawn_err = Some(e.to_string());
                last_out = None;
                forget_git();
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(std::time::Duration::from_millis(200 * (attempt + 1)));
                }
                continue;
            }
        };
        log_git(dir, &program, args, &out);
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
        }
        // 偶发的进程启动失败（Windows 上被杀软拦截等）表现为退出码 5 且无任何输出，重试即可恢复
        let transient = out.stdout.is_empty()
            && out.stderr.is_empty()
            && matches!(out.status.code(), None | Some(5));
        last_out = Some(out);
        if !transient { break; }
        forget_git();
        if attempt + 1 < ATTEMPTS {
            std::thread::sleep(std::time::Duration::from_millis(200 * (attempt + 1)));
        }
    }

    if let Some(out) = last_out {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let detail = if err.is_empty() {
            let code = out.status.code().map(|c| c.to_string()).unwrap_or_else(|| "未知".into());
            format!("退出码 {}（无输出）", code)
        } else {
            err
        };
        return Err(anyhow!("git {} 失败：{}", args.first().copied().unwrap_or(""), detail));
    }
    Err(anyhow!(
        "无法启动 Git：{}",
        last_spawn_err.unwrap_or_else(|| "未知原因".into())
    ))
}

pub(crate) fn try_git(dir: Option<&Path>, args: &[&str]) -> bool {
    run_git(dir, args).is_ok()
}

pub fn sync_dir(data_dir: &Path) -> PathBuf { data_dir.join("sync") }

/// 时间戳比较必须按真实时刻，不能按字符串：`+08:00` 与 `+00:00` 的字典序会判错。
fn newer(a: &str, b: &str) -> bool {
    match (
        chrono::DateTime::parse_from_rfc3339(a),
        chrono::DateTime::parse_from_rfc3339(b),
    ) {
        (Ok(x), Ok(y)) => x > y,
        _ => a > b,
    }
}

/// 同步状态。`git_ready` 由调用方注入：探测 git 要起一个子进程，
/// 设置页每开一次都要问一遍，界面自己问还得再走一趟命令；
/// 由 commands 层把已经探测好的结果传进来，这里只负责拼状态。
pub fn status(db: &Db, settings: &Settings, git_ready: bool) -> Result<SyncStatus> {
    let last = db.state_get("last_sync")?;
    let pending = match &last {
        Some(t) => db.all_notes()?.into_iter().filter(|n| newer(&n.updated_at, t)).count() as i64,
        None => db.all_notes()?.len() as i64,
    };
    // 缺 git 时这里也要报出来：设置页一直显示「未检测到 Git」，
    // 底部那张卡却只看 configured，于是同一个问题两处说法不一致。
    let error = if settings.repo_url.trim().is_empty() {
        Some("crab:no-repo".to_string())
    } else if !git_ready {
        Some("crab:git-missing".to_string())
    } else {
        None
    };
    Ok(SyncStatus {
        configured: !settings.repo_url.trim().is_empty(),
        repo: settings.repo_url.clone(),
        last_sync: last,
        pending,
        error,
        running: false,
    })
}

pub fn configure(db: &Db, config: &SyncConfig, data_dir: &Path) -> Result<SyncStatus> {
    let settings = db.update_settings(serde_json::json!({
        "repo_url": config.repo_url,
        "branch": config.branch.clone().unwrap_or_else(|| "main".to_string()),
    }))?;
    // 保存配置时不碰网络。以前这里直接 ensure_repo，等于替用户 clone 一遍仓库：
    // 私有仓要先认证，大仓要拉全量，第一次填完地址点保存能卡上半分钟，
    // 看着像存不上。仓库副本是同步才需要的东西，交给 sync_now 按需 clone，
    // 分支名大小写对齐（resolve_branch）也在那一步做，这里只管把设置存下来。
    let _ = data_dir;
    status(db, &settings, true)
}

/// 对 URL 的用户信息做百分号编码（令牌里常有 @ : / 等字符）
pub(crate) fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// 把设置里的账号 / 令牌注入 HTTPS 地址；留空或非 HTTPS（如 SSH、本地路径）时原样返回。
/// 这样私有仓库无需依赖系统级 git 凭据配置即可同步。
pub(crate) fn auth_url(url: &str, settings: &Settings) -> String {
    let user = settings.git_user.trim();
    let token = settings.git_token.trim();
    if user.is_empty() || token.is_empty() {
        return url.to_string();
    }
    let rest = match url.trim().strip_prefix("https://") {
        Some(r) => r,
        None => return url.to_string(),
    };
    if rest.contains('@') {
        return url.to_string();
    }
    format!("https://{}:{}@{}", pct(user), pct(token), rest)
}

/// 大小写不敏感的字节序（远端 ref 列表按此比较，行为与不区分大小写的文件系统一致）
fn ci_key(s: &str) -> String {
    s.as_bytes().iter().map(|b| b.to_ascii_lowercase() as char).collect()
}

/// 远端已有的分支：小写字母表 -> 真实名字。
///
/// Git 的 ref 区分大小写，`Crab` 和 `crab` 是两个分支；而 macOS / Windows 的文件系统
/// 不区分大小写，两者会落到同一个工作目录 `refs/remotes/origin/crab`，于是本地永远只能
/// 看到先写进去的那一个。混用的结果就是 push 一直 non-fast-forward，而且报错里两个名字
/// 看起来一模一样，非常难查。这里显式把远端列出来，按「忽略大小写」找到该用的那一个。
fn remote_branches(dir: &Path, url: &str) -> Vec<String> {
    // 同步目录还是空的（首次配置）时没有 remote origin 可问，直接问 URL
    let out = if dir.join(".git").exists() {
        match run_git(Some(dir), &["ls-remote", "--heads", "origin"]) {
            Ok(o) => o,
            Err(_) => return Vec::new(),
        }
    } else {
        match run_git(None, &["ls-remote", "--heads", "--", url]) {
            Ok(o) => o,
            Err(_) => return Vec::new(),
        }
    };
    out.lines()
        .filter_map(|l| l.split('\t').nth(1).map(|s| s.trim().to_string()))
        .filter_map(|r| r.strip_prefix("refs/heads/").map(|s| s.to_string()))
        .collect()
}

/// 把用户填写的分支对齐到远端已有的分支名（忽略大小写）
fn resolve_branch(dir: &Path, url: &str, wanted: &str) -> String {
    let branches = remote_branches(dir, url);
    if branches.iter().any(|b| b == wanted) {
        return wanted.to_string();
    }
    let key = ci_key(wanted);
    let mut matches: Vec<&String> = branches.iter().filter(|b| ci_key(b) == key).collect();
    matches.sort();
    match matches.len() {
        0 => wanted.to_string(),
        1 => matches[0].clone(),
        // 远端同时存在 crab 和 Crab：取提交更新的那个。显式按名字各拉一次，用
        // FETCH_HEAD 的提交时间比较——不能读 refs/remotes/origin/*，那两个名字在
        // 不区分大小写的文件系统上会写进同一个文件，读到谁全看运气。
        _ => {
            let mut best = matches[0].clone();
            let mut best_ts = i64::MIN;
            for b in matches {
                let ts = run_git(
                    Some(dir),
                    &["fetch", "--depth", "1", "origin", &format!("refs/heads/{}", b)],
                )
                .ok()
                .and_then(|_| run_git(Some(dir), &["log", "-1", "--format=%ct", "FETCH_HEAD"]).ok())
                .and_then(|s| s.trim().parse::<i64>().ok())
                .unwrap_or(i64::MIN);
                if ts > best_ts {
                    best_ts = ts;
                    best = b.clone();
                }
            }
            best
        }
    }
}

fn ensure_repo(dir: &Path, url: &str, branch: &str) -> Result<()> {
    if dir.join(".git").exists() {
        // 已存在则更新远端地址，避免用户改仓库后仍推到旧地址
        let _ = run_git(Some(dir), &["remote", "set-url", "origin", url]);
        return Ok(());
    }
    if let Some(parent) = dir.parent() { std::fs::create_dir_all(parent)?; }
    let dir_arg = dir.to_string_lossy().to_string();
    let clone = run_git(None, &["clone", "--branch", branch, "--", url, dir_arg.as_str()]);
    if clone.is_ok() { return Ok(()); }

    // 空仓库或指定分支不存在时，初始化并关联远端
    std::fs::create_dir_all(dir)?;
    run_git(Some(dir), &["init"])?;
    if try_git(Some(dir), &["remote", "get-url", "origin"]) {
        let _ = run_git(Some(dir), &["remote", "set-url", "origin", url]);
    } else {
        run_git(Some(dir), &["remote", "add", "origin", url])?;
    }
    Ok(())
}

fn ensure_identity(dir: &Path) {
    if !try_git(Some(dir), &["config", "user.email"]) {
        let _ = run_git(Some(dir), &["config", "user.email", "crab@local"]);
    }
    if !try_git(Some(dir), &["config", "user.name"]) {
        let _ = run_git(Some(dir), &["config", "user.name", "Crab"]);
    }
}

/// 同一份笔记仓库可能被多个 Crab 同时读写（一台 Mac + 一台 Windows 指向同一个仓库是最常见的
/// 用法）。git 在索引被占用时会直接失败，先自建一把文件锁：等一会儿就重试，实在抢不到
/// 也只是本轮不同步，不会把用户的笔记写坏。
pub struct DirLock {
    path: PathBuf,
}

impl Drop for DirLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl DirLock {
    /// 用 `create_new`（O_EXCL）抢锁：原子操作，两个平台行为一致，不依赖额外的文件锁 API。
    ///
    /// 锁文件放在同步目录**外面**：放在仓库里会被 `git add -A` 提交掉，
    /// 另一台设备 clone 下来就自带一份，于是谁都抢不到锁，同步永远卡在「被占用」。
    pub fn acquire(dir: &Path) -> Result<Self> {
        let parent = dir.parent().unwrap_or(dir);
        std::fs::create_dir_all(parent)?;
        let path = parent.join("sync.lock");
        for attempt in 0..40 {
            match std::fs::OpenOptions::new().create_new(true).write(true).open(&path) {
                Ok(mut f) => {
                    use std::io::Write;
                    let _ = writeln!(f, "{}", std::process::id());
                    return Ok(Self { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // 上一轮同步崩溃时锁文件可能留着没人清，超过 2 分钟就当作过期接管
                    if attempt >= 8 {
                        let stale = std::fs::metadata(&path)
                            .and_then(|m| m.modified())
                            .map(|t| t.elapsed().map(|d| d.as_secs() > 120).unwrap_or(false))
                            .unwrap_or(true);
                        if stale {
                            let _ = std::fs::remove_file(&path);
                            if let Ok(mut f) =
                                std::fs::OpenOptions::new().create_new(true).write(true).open(&path)
                            {
                                use std::io::Write;
                                let _ = writeln!(f, "{}", std::process::id());
                                return Ok(Self { path });
                            }
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                Err(e) => return Err(anyhow!("无法锁定同步目录：{}", e)),
            }
        }
        Err(anyhow!("同步目录正被另一个 Crab 使用，请稍后重试"))
    }
}

fn read_remote_notes(dir: &Path) -> Result<HashMap<String, Frontmatter>> {
    let mut map = HashMap::new();
    if !dir.exists() { return Ok(map); }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("md") { continue; }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.ends_with(".conflict.md") { continue; }
        let raw = match std::fs::read_to_string(&path) { Ok(s) => s, Err(_) => continue };
        match parse_frontmatter(&raw) {
            Ok(fm) => { map.insert(fm.id.clone(), fm); }
            Err(_) => continue,
        }
    }
    Ok(map)
}

/// 把 `from` 里的文件合并到 `to`（已存在的同名文件不覆盖）。
/// 图片以内容命名，同名即同图，合并不会产生歧义。
fn copy_dir_merge(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() { return Ok(()); }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        if !src.is_file() { continue; }
        let dst = to.join(entry.file_name());
        if dst.exists() { continue; }
        if let Err(e) = std::fs::copy(&src, &dst) {
            log_line(&format!("[assets] 复制失败 {:?} -> {:?}: {}", src, dst, e));
        }
    }
    Ok(())
}

/// 同步目录是「可再生的缓存」：除 .git 与冲突副本外全部清掉再重建，
/// 这样仓库里永远只有笔记文件，不会混进源码等无关内容。
fn clean_generated(dir: &Path) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == ".git" { continue; }
        if name.ends_with(".conflict.md") { continue; }
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    Ok(())
}

/// 把 HEAD 挪到目标提交，但保留工作区里未提交的笔记改动。
///
/// 多端并发时本地已经攒了几个提交，中途可能又编辑了笔记，这些改动没道理因为
/// 一次 `reset --hard` 丢掉。
fn reset_keep(dir: &Path, target: &str) -> Result<()> {
    run_git(Some(dir), &["reset", "-q", "--mixed", target])?;
    run_git(Some(dir), &["checkout", "--", "."])?;
    Ok(())
}

/// 一次同步尝试：返回 Ok(Some(远端最新提交)) 表示已推送成功；Ok(None) 表示本轮没有东西要推；
/// Err 里带上 git 的原始报错。
fn sync_once(
    db: &Db,
    data_dir: &Path,
    dir: &Path,
    branch: &str,
    last_sync: &Option<String>,
) -> Result<Option<String>> {
    // 拉取远端。显式指名分支并改用 FETCH_HEAD：`refs/remotes/origin/<branch>` 在
    // 大小写不敏感的文件系统上可能与 `Crab`/`crab` 的另一个分支共用同一个 ref 文件，
    // 读到谁全看谁先落盘，这正是之前 non-fast-forward 反复失败的根因。
    //
    // 远端有新提交时不再 `reset --hard`（那会丢掉上一次合并留下的冲突副本），
    // 改成混合重置：工作区里带 .conflict.md 的未跟踪文件原地保留。
    let fetched = run_git(Some(dir), &["fetch", "origin", &format!("refs/heads/{}", branch)])
        .ok()
        .filter(|_| try_git(Some(dir), &["rev-parse", "--verify", "--quiet", "FETCH_HEAD"]))
        .map(|_| "FETCH_HEAD");
    if let Some(remote_ref) = fetched {
        // HEAD 还没出生（clone 失败后 init 出来的空仓库）时直接对齐远端；
        // 否则比较一下远端是否领先，领先才需要重置。
        let unborn = !try_git(Some(dir), &["rev-parse", "--verify", "--quiet", "HEAD"]);
        let ahead = if unborn {
            1
        } else {
            run_git(Some(dir), &["rev-list", "--count", &format!("HEAD..{}", remote_ref)])
                .ok()
                .and_then(|s| s.trim().parse::<i64>().ok())
                .unwrap_or(0)
        };
        if ahead > 0 {
            reset_keep(dir, remote_ref)?;
        }
    }

    let remote = read_remote_notes(dir)?;
    let local_notes = db.all_notes()?;

    // 远端仓库里的图片先落到本地，保证接下来写入的笔记引用不会断链
    let local_assets = data_dir.join("assets");
    copy_dir_merge(&dir.join("assets"), &local_assets)?;

    // 只有第一次同步需要「本机改过没有」这个判断。之后同步目录会被本地库整个重写成
    // 权威快照，再拿它当合并基线就永远是「本机改过」，每次同步都冒一份冲突副本。
    // 合并基线换成 last_sync 之后：本轮没动过的笔记直接采用远端（远端有更新时，
    // 本机这一轮没改，覆盖不丢东西）；本轮动过的笔记才真有可能是双端同时编辑。
    let first_sync = last_sync.is_none();
    for (id, fm) in &remote {
        let local = local_notes.iter().find(|n| &n.id == id);
        if fm.deleted {
            if let Some(n) = local {
                let local_newer = last_sync.as_ref().map(|t| newer(&n.updated_at, t)).unwrap_or(true);
                if !local_newer { db.purge(id)?; }
            }
            continue;
        }
        match local {
            None => { db.upsert_from_sync(fm)?; }
            Some(n) => {
                if !newer(&fm.updated_at, &n.updated_at) { continue; }
                // 本机这条笔记的修改时间晚于上次同步 => 本轮改过；时间戳相同 => 双方内容一致，
                // 不需要合并，也不需要留冲突副本。
                let local_changed = first_sync
                    || last_sync.as_ref().map(|t| newer(&n.updated_at, t)).unwrap_or(true);
                if local_changed && n.device_id != fm.device_id && n.content != fm.body {
                    db.add_conflict(id, &n.title, &n.content, &fm.body)?;
                    // 本机这一版的改动会被远端覆盖。只写进 conflicts 表用户是看不见的
                    // （界面上没有那个入口），所以另外存一份「本地副本」笔记：
                    // 两边内容都在列表里，留哪份由用户决定，不会静默丢字。
                    let now = Utc::now().to_rfc3339();
                    db.insert_note(&crate::models::Note {
                        id: uuid::Uuid::new_v4().to_string(),
                        title: format!("{}（本地副本）", n.title),
                        content: n.content.clone(),
                        tags: n.tags.clone(),
                        pinned: false,
                        archived: false,
                        trashed: false,
                        created_at: now.clone(),
                        updated_at: now.clone(),
                        device_id: crate::db::device_id(),
                        word_count: crate::markdown::word_count(&n.content),
                    })?;
                }
                db.upsert_from_sync(fm)?;
            }
        }
    }
    // 从权威库重新生成全部同步文件（含墓碑）
    clean_generated(dir)?;
    for n in db.all_notes()? {
        let path = dir.join(safe_filename(&n));
        std::fs::write(path, serialize_note(&n))?;
    }
    // 图片随笔记一起提交：assets/ 目录与笔记文件同级，正文里用相对路径引用
    copy_dir_merge(&local_assets, &dir.join("assets"))?;

    // git init 的默认分支可能叫 master，先对齐到用户配置的分支名，否则首次 push 会因 refspec 不存在失败
    let current = run_git(Some(dir), &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    if current != branch {
        if run_git(Some(dir), &["branch", "-M", branch]).is_err() {
            // 未出生分支或分支被占用时退化为直接改写 HEAD 指向
            let _ = run_git(Some(dir), &["symbolic-ref", "HEAD", &format!("refs/heads/{}", branch)]);
        }
    }

    run_git(Some(dir), &["add", "-A"])?;
    let changes = run_git(Some(dir), &["status", "--porcelain"])?;
    if !changes.is_empty() {
        let msg = format!("crab sync {}", Utc::now().to_rfc3339());
        run_git(Some(dir), &["commit", "-m", &msg])?;
    }

    // 首次同步到空仓库时远端还没有对应分支，必须无条件 push
    let push = run_git(Some(dir), &["push", "-u", "origin", branch]);
    match push {
        Ok(_) => Ok(Some(
            run_git(Some(dir), &["rev-parse", "HEAD"]).unwrap_or_default(),
        )),
        Err(e) => Err(e),
    }
}

/// 远端在本轮之后又前进了（另一台设备刚推过一次）。这类失败重拉一次再推就能解决。
fn is_non_fast_forward(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("non-fast-forward")
        || e.contains("fetch first")
        || e.contains("updates were rejected")
        || e.contains("tip of your current branch is behind")
        || e.contains("stale info")
}

/// 用合并的方式把本地提交接在远端之后：多端各自提交时不做变基（变基会把同一份笔记
/// 的两次编辑排成前后脚，冲突副本反而更难认），合并提交更贴合「两台设备各写各的」这个语义。
fn merge_with_remote(dir: &Path, branch: &str) -> Result<()> {
    run_git(Some(dir), &["fetch", "origin", &format!("refs/heads/{}", branch)])?;
    if !try_git(Some(dir), &["rev-parse", "--verify", "--quiet", "FETCH_HEAD"]) {
        return Err(anyhow!("远端分支 {} 不存在", branch));
    }
    run_git(Some(dir), &["add", "-A"]).ok();
    if !run_git(Some(dir), &["status", "--porcelain"]).unwrap_or_default().is_empty() {
        let _ = run_git(Some(dir), &["commit", "-m", &format!("crab sync {}", Utc::now().to_rfc3339())]);
    }
    // 另一台设备可能删掉了这台设备正在改的文件，这种冲突不阻塞同步：一律以本地为准，
    // 权威内容在 SQLite 里，下一轮重写同步目录时自然会把正确内容写回来。
    if !try_git(Some(dir), &["merge", "--no-edit", "-X", "ours", "FETCH_HEAD"]) {
        let _ = run_git(Some(dir), &["merge", "--abort"]);
        return Err(anyhow!("合并远端改动失败"));
    }
    Ok(())
}

/// 冲突处理：拉取远端、写回笔记、重新生成文件、提交、推送，
/// 遇到对端并发推送时最多重试 3 轮。
pub fn sync_now(db: &Db, settings: &Settings, data_dir: &Path) -> Result<SyncStatus> {
    // 这里先不当成「有 git」，紧接着的两段就是权威判定（真的调一次 git --version）
    let mut state = status(db, settings, true)?;
    // 这两句只报码：提示得跟着界面语言走，而 git 自己的报错（下面那些）是用户
    // 排查时要看的原文，两种东西不能混在一层里。前端认不出的码原样显示。
    if settings.repo_url.trim().is_empty() {
        state.error = Some("crab:no-repo".into());
        return Ok(state);
    }
    // 用一次真实的 git 调用确认环境可用（内部带重试与重新解析），避免误报「没有 git」
    if run_git(None, &["--version"]).is_err() {
        state.error = Some("crab:git-missing".into());
        return Ok(state);
    }
    state.running = true;

    let dir = sync_dir(data_dir);
    let wanted = if settings.branch.trim().is_empty() { "main".to_string() } else { settings.branch.trim().to_string() };
    let auth = auth_url(&settings.repo_url, settings);

    // 远端分支名大小写与设置里不一致时（例如实际是 crab，设置里写成 Crab）自动纠正，
    // 下次直接按远端的真实名字同步，不再产生第二个分支。
    let branch = resolve_branch(&dir, &auth, &wanted);
    ensure_repo(&dir, &auth, &branch)?;
    ensure_identity(&dir);
    if branch != wanted {
        log_line(&format!("[branch] 设置里是 {}，远端实际是 {}，按远端为准", wanted, branch));
        db.update_settings(serde_json::json!({ "branch": branch }))?;
    }

    let last_sync = db.state_get("last_sync")?;
    let _guard = DirLock::acquire(&dir)?;

    let mut push_error: Option<String> = None;
    let mut synced = false;
    for attempt in 0..3 {
        match sync_once(db, data_dir, &dir, &branch, &last_sync) {
            Ok(_) => { synced = true; break; }
            Err(e) => {
                let text = e.to_string();
                if attempt < 2 && is_non_fast_forward(&text) {
                    log_line(&format!("[push] 第 {} 轮被远端抢先，合并后重试：{}", attempt + 1, text));
                    if merge_with_remote(&dir, &branch).is_err() {
                        // 工作区可能有残留状态，退回混合重置，下一轮重新生成文件
                        let _ = run_git(Some(&dir), &["reset", "-q", "--mixed"]);
                        continue;
                    }
                    continue;
                }
                push_error = Some(text);
                break;
            }
        }
    }
    if !synced && push_error.is_none() {
        push_error = Some("连续多次推送都失败，请稍后重试".into());
    }

    let now = Utc::now().to_rfc3339();
    db.state_set("last_sync", &now)?;
    // 能跑到这里说明 git 一定可用（前面已经用它推过代码）
    let mut result = status(db, settings, true)?;
    if result.error.is_none() { result.error = push_error; }
    if let Err(e) = std::fs::create_dir_all(data_dir.join("assets")) {
        result.error = Some(format!("附件目录创建失败：{}", e));
    }
    Ok(result)
}


#[cfg(test)]
mod tests {
    use super::*;

    /// 图片要跟着笔记一起进仓库，并且能原样留在同步目录里
    #[test]
    fn sync_commits_assets_alongside_notes() {
        let root = std::env::temp_dir().join(format!("crab-sync-test-{}", uuid::Uuid::new_v4()));
        let data_dir = root.join("data");
        let bare = root.join("repo.git");
        std::fs::create_dir_all(data_dir.join("assets")).unwrap();

        let db = Db::open(&data_dir.join("crab.db")).unwrap();
        let note = db.create_note().unwrap();
        db.update_note(&note.id, serde_json::json!({
            "content": "# 图片测试\n\n![](assets/pic.png)\n"
        })).unwrap();
        std::fs::write(data_dir.join("assets").join("pic.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();

        run_git(None, &["init", "--bare", bare.to_str().unwrap()]).unwrap();

        let settings = Settings {
            repo_url: bare.to_string_lossy().to_string(),
            branch: "main".into(),
            ..Default::default()
        };
        let state = sync_now(&db, &settings, &data_dir).unwrap();
        assert!(state.error.is_none(), "同步报错：{:?}", state.error);


        // 裸仓库的 HEAD 默认指向 master，直接按分支名查；中文文件名需要关掉 quotepath
        let files = run_git(None, &["-c", "core.quotepath=false", "--git-dir", bare.to_str().unwrap(), "ls-tree", "-r", "--name-only", "main"]).unwrap();
        assert!(files.contains("assets/pic.png"), "仓库里缺少图片：{}", files);
        assert!(files.contains(&format!("{}-{}.md", "图片测试", note.id)), "仓库里缺少笔记：{}", files);

        // 同步目录本身也保留图片，便于下一次增量提交
        let listing: Vec<String> = std::fs::read_dir(sync_dir(&data_dir))
            .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect())
            .unwrap_or_default();
        assert!(
            sync_dir(&data_dir).join("assets").join("pic.png").exists(),
            "同步目录里没有图片，顶层内容：{:?}", listing
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 远端新增的图片要落到本地，否则拉下来的笔记会断图
    #[test]
    fn pull_brings_remote_assets_local() {
        let root = std::env::temp_dir().join(format!("crab-sync-pull-{}", uuid::Uuid::new_v4()));
        let bare = root.join("repo.git");
        let seed = root.join("seed");
        std::fs::create_dir_all(seed.join("assets")).unwrap();
        run_git(None, &["init", "--bare", bare.to_str().unwrap()]).unwrap();

        // 用一个「另一台设备」的数据目录先推一次，带上图片
        let remote_data = root.join("remote");
        std::fs::create_dir_all(remote_data.join("assets")).unwrap();
        let rdb = Db::open(&remote_data.join("crab.db")).unwrap();
        let n = rdb.create_note().unwrap();
        rdb.update_note(&n.id, serde_json::json!({ "content": "# 远端笔记\n\n![](assets/remote.png)\n" })).unwrap();
        std::fs::write(remote_data.join("assets").join("remote.png"), b"\x89PNG\r\n\x1a\nremote").unwrap();
        let cfg = Settings { repo_url: bare.to_string_lossy().to_string(), branch: "main".into(), ..Default::default() };
        sync_now(&rdb, &cfg, &remote_data).unwrap();

        // 本机是全新目录，同步后应当拿到笔记与图片
        let local_data = root.join("local");
        std::fs::create_dir_all(local_data.join("assets")).unwrap();
        let ldb = Db::open(&local_data.join("crab.db")).unwrap();
        sync_now(&ldb, &cfg, &local_data).unwrap();

        assert!(ldb.get_note(&n.id).unwrap().is_some(), "远端笔记没有拉下来");
        assert!(local_data.join("assets").join("remote.png").exists(), "远端图片没有落到本地");

        let _ = std::fs::remove_dir_all(&root);
    }

    /* ---------------- 多端并发（一台 Mac + 一台 Windows 指向同一个仓库） ---------------- */

    /// 用「另一台设备」的身份直接往仓库里推一个提交，模拟对端刚同步过
    fn push_from_other_device(bare: &Path, work: &Path, branch: &str, note: &crate::models::Note) {
        std::fs::create_dir_all(work).unwrap();
        run_git(None, &["clone", "--branch", branch, "--", bare.to_str().unwrap(), work.to_str().unwrap()])
            .or_else(|_| run_git(None, &["clone", "--", bare.to_str().unwrap(), work.to_str().unwrap()]))
            .unwrap();
        std::fs::write(work.join(crate::markdown::safe_filename(note)), crate::markdown::serialize_note(note))
            .unwrap();
        run_git(Some(work), &["add", "-A"]).unwrap();
        run_git(Some(work), &["commit", "-m", "other device"]).unwrap();
        run_git(Some(work), &["push", "origin", &format!("HEAD:refs/heads/{}", branch)]).unwrap();
    }

    fn foreign_note(id: &str, title: &str, updated: &str) -> crate::models::Note {
        crate::models::Note {
            id: id.into(), title: title.into(), content: format!("# {}\n\n对端内容\n", title),
            tags: vec![], pinned: false, archived: false, trashed: false,
            created_at: updated.into(), updated_at: updated.into(),
            device_id: "other-device".into(), word_count: 3,
        }
    }

    /// 对端在自己提交之后又推了一次：本轮同步必须自己合上，不能把 non-fast-forward 抛给用户
    #[test]
    fn sync_recovers_when_remote_advanced_midway() {
        let root = std::env::temp_dir().join(format!("crab-sync-race-{}", uuid::Uuid::new_v4()));
        let bare = root.join("repo.git");
        let data = root.join("mine");
        std::fs::create_dir_all(data.join("assets")).unwrap();
        run_git(None, &["init", "--bare", bare.to_str().unwrap()]).unwrap();

        let db = Db::open(&data.join("crab.db")).unwrap();
        let mine = db.create_note().unwrap();
        db.update_note(&mine.id, serde_json::json!({ "content": "# 本机笔记\n\n第一段\n" })).unwrap();
        let cfg = Settings { repo_url: bare.to_string_lossy().to_string(), branch: "main".into(), ..Default::default() };
        sync_now(&db, &cfg, &data).unwrap();

        // 本机攒了一个还没推出去的提交，同时远端也被对端推进了一格
        let dir = sync_dir(&data);
        std::fs::write(dir.join("local-only.md"), "---\ncrab_id: \"local-only\"\ncrab_title: \"本地未推送\"\ncrab_tags: []\ncrab_pinned: false\ncrab_archived: false\ncrab_deleted: false\ncrab_updated: \"2026-01-01T00:00:00+00:00\"\ncrab_device: \"mine\"\n---\n本地未推送\n").unwrap();
        run_git(Some(&dir), &["add", "-A"]).unwrap();
        run_git(Some(&dir), &["commit", "-m", "local only"]).unwrap();
        push_from_other_device(&bare, &root.join("theirs"), "main", &foreign_note("remote-1", "对端笔记", "2026-01-02T00:00:00+00:00"));

        let state = sync_now(&db, &cfg, &data).unwrap();
        assert!(state.error.is_none(), "对端抢先时同步失败：{:?}", state.error);

        // 两边的笔记都要在远端：本机那份（含未推送的提交内容）与对端那份
        let files = run_git(None, &["-c", "core.quotepath=false", "--git-dir", bare.to_str().unwrap(), "ls-tree", "-r", "--name-only", "main"]).unwrap();
        assert!(files.contains("local-only.md"), "本机未推送的提交被丢了：{}", files);
        assert!(files.contains("对端笔记-remote-1.md"), "对端笔记不见了：{}", files);
        // 自己的笔记不能被对端覆盖掉
        assert_eq!(db.get_note(&mine.id).unwrap().unwrap().content, "# 本机笔记\n\n第一段\n");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 分支名大小写不一致时（远端 crab，设置里 Crab）以远端为准：
    /// 否则每次同步都会新建一个分支，还永远推不上去。
    #[test]
    fn branch_case_follows_the_remote_branch() {
        let root = std::env::temp_dir().join(format!("crab-sync-case-{}", uuid::Uuid::new_v4()));
        let bare = root.join("repo.git");
        let data = root.join("mine");
        std::fs::create_dir_all(data.join("assets")).unwrap();
        run_git(None, &["init", "--bare", bare.to_str().unwrap()]).unwrap();

        let db = Db::open(&data.join("crab.db")).unwrap();
        db.create_note().unwrap();
        // 远端只有小写的 crab
        push_from_other_device(&bare, &root.join("seed"), "master", &foreign_note("seed-1", "种子", "2026-01-01T00:00:00+00:00"));
        run_git(Some(&root.join("seed")), &["push", "origin", "HEAD:refs/heads/crab"]).unwrap();

        let cfg = Settings { repo_url: bare.to_string_lossy().to_string(), branch: "Crab".into(), ..Default::default() };
        let state = sync_now(&db, &cfg, &data).unwrap();
        assert!(state.error.is_none(), "分支大小写不一致时同步失败：{:?}", state.error);

        assert_eq!(db.settings().unwrap().branch, "crab", "设置里的分支名没有被纠正成远端的真实名字");
        let heads = run_git(None, &["ls-remote", "--heads", "--", bare.to_str().unwrap()]).unwrap();
        assert!(!heads.contains("refs/heads/Crab"), "又冒出了一个 Crab 分支：{}", heads);
        // 对端的笔记也要照常拉下来
        assert!(db.get_note("seed-1").unwrap().is_some(), "种子笔记没有拉下来");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 双端在上次同步之后都改过同一条笔记：采用远端版本，同时把本机那一版落成
    /// 一条看得见的「本地副本」，不能悄悄吃掉用户的字。
    #[test]
    fn both_sides_edited_keeps_a_visible_local_copy() {
        let root = std::env::temp_dir().join(format!("crab-sync-conflict-{}", uuid::Uuid::new_v4()));
        let bare = root.join("repo.git");
        let data = root.join("mine");
        std::fs::create_dir_all(data.join("assets")).unwrap();
        run_git(None, &["init", "--bare", bare.to_str().unwrap()]).unwrap();

        let db = Db::open(&data.join("crab.db")).unwrap();
        let shared = db.create_note().unwrap();
        db.update_note(&shared.id, serde_json::json!({ "content": "# 共享笔记\n\n共同起点\n" })).unwrap();
        let cfg = Settings { repo_url: bare.to_string_lossy().to_string(), branch: "main".into(), ..Default::default() };
        sync_now(&db, &cfg, &data).unwrap();

        // 对端把这条笔记改新了（同一 id、更新的 device）
        let mut theirs = foreign_note(&shared.id, "共享笔记", "2099-01-01T00:00:00+00:00");
        theirs.content = "# 共享笔记\n\n对端改的\n".into();
        push_from_other_device(&bare, &root.join("theirs"), "main", &theirs);

        // 本机也在上次同步之后改过它
        db.update_note(&shared.id, serde_json::json!({ "content": "# 共享笔记\n\n本机改的\n" })).unwrap();

        let state = sync_now(&db, &cfg, &data).unwrap();
        assert!(state.error.is_none(), "冲突处理时同步失败：{:?}", state.error);
        assert_eq!(
            db.get_note(&shared.id).unwrap().unwrap().content.trim_end(),
            "# 共享笔记\n\n对端改的",
            "远端版本应当胜出"
        );

        let copies: Vec<_> = db.all_notes().unwrap().into_iter().filter(|n| n.title.ends_with("（本地副本）")).collect();
        assert_eq!(copies.len(), 1, "本机那一版没有留成副本");
        assert!(copies[0].content.contains("本机改的"), "副本内容不对：{}", copies[0].content);
        assert!(db.conflicts().unwrap().len() >= 1, "冲突记录也要留下来");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 反复失败的 push 报错要认得出来（文案取自真实报错），否则重试逻辑不会启动
    #[test]
    fn non_fast_forward_is_detected() {
        let real = "git push 失败：To https://git.unissense.tech/mula/nex_crab.git ! [rejected] Crab -> Crab (non-fast-forward) \
                    error: failed to push some refs hint: Updates were rejected because the tip of your current branch is behind";
        assert!(is_non_fast_forward(real));
        assert!(is_non_fast_forward("! [rejected] main -> main (fetch first)"));
        assert!(is_non_fast_forward("hint: Updates were rejected because the remote contains work that you do not have locally"));
        assert!(!is_non_fast_forward("git commit 失败：nothing to commit"));
        assert!(!is_non_fast_forward("fatal: Could not read from remote repository"));
    }

    /// 同步目录被另一份 Crab 占着时，直接给出可读的提示，不并发写坏仓库
    #[test]
    fn dir_lock_is_exclusive_and_releasable() {
        let root = std::env::temp_dir().join(format!("crab-sync-lock-{}", uuid::Uuid::new_v4()));
        let dir = root.join("sync");
        std::fs::create_dir_all(&dir).unwrap();
        let held = DirLock::acquire(&dir).unwrap();
        assert!(root.join("sync.lock").exists(), "锁文件要在仓库外面");
        assert!(!dir.join("sync.lock").exists() && !dir.join(".crab.lock").exists(), "锁文件不能落在同步目录里，否则会被提交进仓库");
        // 同一份 Crab 之外的使用者占着目录时，等一会儿就报错，不死等
        let busy = match DirLock::acquire(&dir) {
            Ok(_) => panic!("锁被占着时不该再拿到锁"),
            Err(e) => e,
        };
        assert!(busy.to_string().contains("另一个 Crab"), "报错文案要能看懂：{}", busy);
        drop(held);
        assert!(!root.join("sync.lock").exists(), "释放后要清掉锁文件");
        assert!(DirLock::acquire(&dir).is_ok(), "释放之后应当能重新拿到锁");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 同步状态要与设置页说同一件事：没填仓库、或机器上没有 git，都必须报出原因。
    /// 以前 status() 永远返回 error: None，于是底部那张卡写着「已连接」，
    /// 设置页却同时显示「未检测到 Git」——同一个问题两种说法。
    ///
    /// git 探测结果由调用方注入，所以这里不依赖真机装没装 git。
    #[test]
    fn status_reports_why_sync_cannot_run() {
        let root = std::env::temp_dir().join(format!("crab-sync-status-{}", uuid::Uuid::new_v4()));
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let db = Db::open(&data.join("crab.db")).unwrap();
        let repo = Settings { repo_url: "/tmp/some-repo.git".into(), ..Default::default() };

        // 还没填仓库：先说这个，比「没有 git」更贴近用户下一步要做的事
        let state = status(&db, &Settings::default(), true).unwrap();
        assert!(!state.configured);
        assert_eq!(state.error.as_deref(), Some("crab:no-repo"));

        // 地址填了但没有 git：报 git-missing，不能报成配置问题
        let state = status(&db, &repo, false).unwrap();
        assert!(state.configured, "地址填了就算已配置");
        assert_eq!(state.error.as_deref(), Some("crab:git-missing"));

        // 两者都正常：不报错
        let state = status(&db, &repo, true).unwrap();
        assert!(state.error.is_none(), "环境正常时不该报错：{:?}", state.error);

        let _ = std::fs::remove_dir_all(&root);
    }
}
