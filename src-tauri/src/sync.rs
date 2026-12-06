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
        list.push("/usr/bin/git".to_string());
        list.push("/usr/local/bin/git".to_string());
        list.push("/opt/homebrew/bin/git".to_string());
    }
    list.push("git".to_string());
    list
}

static GIT_CACHE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// 丢弃缓存的 git 路径，下次调用重新探测
fn forget_git() {
    if let Ok(mut guard) = GIT_CACHE.lock() { *guard = None; }
}

/// 解析可用的 git：缓存命中的路径每次都会复验，失效时重新解析（自愈）。
fn git_program() -> String {
    if let Ok(guard) = GIT_CACHE.lock() {
        if let Some(p) = guard.as_ref() {
            if probe_git(p) { return p.clone(); }
        }
    }
    let mut found = String::from("git");
    for c in git_candidates() {
        if probe_git(&c) { found = c; break; }
    }
    if let Ok(mut guard) = GIT_CACHE.lock() { *guard = Some(found.clone()); }
    found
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
    let mut program = git_program();
    let mut out = spawn_git(&program, dir, args)?;
    log_git(dir, &program, args, &out);
    // 极端情况下（PATH 里是残破的 git 包装器）进程会静默失败，换一个 git 再试一次
    if !out.status.success()
        && out.stdout.is_empty()
        && out.stderr.is_empty()
    {
        forget_git();
        let retry_program = git_program();
        if retry_program != program {
            program = retry_program;
            out = spawn_git(&program, dir, args)?;
            log_git(dir, &program, args, &out);
        }
    }
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let detail = if err.is_empty() {
            let code = out.status.code().map(|c| c.to_string()).unwrap_or_else(|| "未知".into());
            format!("退出码 {}（{} 无输出）", code, program)
        } else {
            err
        };
        return Err(anyhow!("git {} 失败：{}", args.first().copied().unwrap_or(""), detail));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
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

pub fn status(db: &Db, settings: &Settings) -> Result<SyncStatus> {
    let last = db.state_get("last_sync")?;
    let pending = match &last {
        Some(t) => db.all_notes()?.into_iter().filter(|n| newer(&n.updated_at, t)).count() as i64,
        None => db.all_notes()?.len() as i64,
    };
    Ok(SyncStatus {
        configured: !settings.repo_url.trim().is_empty(),
        repo: settings.repo_url.clone(),
        last_sync: last,
        pending,
        error: None,
        running: false,
    })
}

pub fn configure(db: &Db, config: &SyncConfig, data_dir: &Path) -> Result<SyncStatus> {
    let settings = db.update_settings(serde_json::json!({
        "repo_url": config.repo_url,
        "branch": config.branch.clone().unwrap_or_else(|| "main".to_string()),
    }))?;
    if !config.repo_url.trim().is_empty() {
        ensure_repo(&sync_dir(data_dir), &config.repo_url, &settings.branch)?;
    }
    status(db, &settings)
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

pub fn sync_now(db: &Db, settings: &Settings, data_dir: &Path) -> Result<SyncStatus> {
    let mut state = status(db, settings)?;
    if settings.repo_url.trim().is_empty() {
        state.error = Some("请先在设置中指定 Git 仓库".into());
        return Ok(state);
    }
    // 用一次真实的 git 调用确认环境可用（内部带重试与重新解析），避免误报「没有 git」
    if run_git(None, &["--version"]).is_err() {
        state.error = Some("未检测到可用的 Git，请先安装 Git for Windows（git-scm.com）后重试".into());
        return Ok(state);
    }
    state.running = true;

    let dir = sync_dir(data_dir);
    let branch = if settings.branch.trim().is_empty() { "main" } else { &settings.branch };
    ensure_repo(&dir, &settings.repo_url, branch)?;
    ensure_identity(&dir);

    // 拉取远端：同步目录是可再生的缓存，直接对齐远端，本地权威数据在 SQLite
    if try_git(Some(&dir), &["fetch", "origin"]) {
        let remote_ref = format!("refs/remotes/origin/{}", branch);
        if try_git(Some(&dir), &["rev-parse", "--verify", remote_ref.as_str()]) {
            run_git(Some(&dir), &["reset", "--hard", remote_ref.as_str()])?;
        }
    }

    let remote = read_remote_notes(&dir)?;
    let last_sync = db.state_get("last_sync")?;
    let local_notes = db.all_notes()?;

    for (id, fm) in &remote {
        let local = local_notes.iter().find(|n| &n.id == id);
        if fm.deleted {
            if let Some(n) = local {
                let local_newer = last_sync.as_ref().map(|t| newer(&n.updated_at, t)).unwrap_or(false);
                if !local_newer { db.purge(id)?; }
            }
            continue;
        }
        match local {
            None => { db.upsert_from_sync(fm)?; }
            Some(n) => {
                if !newer(&fm.updated_at, &n.updated_at) { continue; }
                let local_changed = last_sync.as_ref().map(|t| newer(&n.updated_at, t)).unwrap_or(false);
                if local_changed && n.device_id != fm.device_id {
                    db.add_conflict(id, &n.title, &n.content, &fm.body)?;
                    let mut conflict_fm = fm.clone();
                    conflict_fm.title = format!("[冲突副本] {}", fm.title);
                    let path = dir.join(format!("{}.conflict.md", id));
                    let _ = std::fs::write(path, serialize_note(&fm_to_note(&conflict_fm)));
                } else {
                    db.upsert_from_sync(fm)?;
                }
            }
        }
    }

    // 从权威库重新生成全部同步文件（含墓碑）
    clean_generated(&dir)?;
    for n in db.all_notes()? {
        let path = dir.join(safe_filename(&n));
        std::fs::write(path, serialize_note(&n))?;
    }

    // git init 的默认分支可能叫 master，先对齐到用户配置的分支名，否则首次 push 会因 refspec 不存在失败
    let current = run_git(Some(&dir), &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    if current != branch {
        if run_git(Some(&dir), &["branch", "-M", branch]).is_err() {
            // 未出生分支或分支被占用时退化为直接改写 HEAD 指向
            let _ = run_git(Some(&dir), &["symbolic-ref", "HEAD", &format!("refs/heads/{}", branch)]);
        }
    }

    run_git(Some(&dir), &["add", "-A"])?;
    let changes = run_git(Some(&dir), &["status", "--porcelain"])?;
    if !changes.is_empty() {
        let msg = format!("crab sync {}", Utc::now().to_rfc3339());
        run_git(Some(&dir), &["commit", "-m", &msg])?;
    }

    // 首次同步到空仓库时远端还没有对应分支，必须无条件 push
    let mut push_error: Option<String> = None;
    if let Err(e) = run_git(Some(&dir), &["push", "-u", "origin", branch]) {
        push_error = Some(e.to_string());
    }

    let now = Utc::now().to_rfc3339();
    db.state_set("last_sync", &now)?;
    let mut result = status(db, settings)?;
    if result.error.is_none() { result.error = push_error; }
    if let Err(e) = std::fs::create_dir_all(data_dir.join("assets")) {
        result.error = Some(format!("附件目录创建失败：{}", e));
    }
    Ok(result)
}

fn fm_to_note(fm: &Frontmatter) -> crate::models::Note {
    crate::models::Note {
        id: fm.id.clone(), title: fm.title.clone(), content: fm.body.clone(), tags: fm.tags.clone(),
        pinned: fm.pinned, archived: fm.archived, trashed: fm.deleted,
        created_at: fm.updated_at.clone(), updated_at: fm.updated_at.clone(),
        device_id: fm.device_id.clone(), word_count: crate::markdown::word_count(&fm.body),
    }
}
