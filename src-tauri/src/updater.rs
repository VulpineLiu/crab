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

pub fn install(path: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let is_msi = path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("msi")).unwrap_or(false);
        let mut cmd = if is_msi {
            let mut c = std::process::Command::new("msiexec");
            c.arg("/i").arg(path);
            c
        } else {
            std::process::Command::new(path)
        };
        cmd.creation_flags(DETACHED_PROCESS)
            .spawn()
            .map_err(|e| anyhow!("无法启动安装程序：{}", e))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| anyhow!("无法打开安装包：{}", e))?;
        return Ok(());
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = path;
        Err(anyhow!("当前平台不支持自动安装，请手动打开安装包"))
    }
}
