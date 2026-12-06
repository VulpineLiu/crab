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
fn log_line(data_dir: &Path, msg: &str) {
    use std::io::Write;
    let path = data_dir.join("update.log");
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

/// 生成升级助手脚本：等当前进程退出 → 静默安装 → 重新拉起新版本。
///
/// 之前用 cmd 批处理里的 `start`，而 `start` 会走 ShellExecute：
/// 路径稍不合规就弹「Windows 找不到 …」的系统对话框，批处理还按本地
/// 代码页解析，中文用户名会乱码。PowerShell 的 Start-Process 直接调
/// CreateProcess，参数以数组传入，不用拼引号，路径也能用 UTF-16。
#[cfg(target_os = "windows")]
fn helper_script(install_cmd: &str, exe: &str, pid: u32, log: &str) -> String {
    let mut s = String::new();
    let log = log.replace('\'', "''");
    let mark = |s: &mut String, msg: &str| {
        s.push_str(&format!("Add-Content -LiteralPath '{}' -Value ('{} ' + (Get-Date -Format o))\n", log, msg));
    };
    s.push_str("$ErrorActionPreference = 'SilentlyContinue'\n");
    mark(&mut s, "helper start");
    s.push_str(&format!("$p = Get-Process -Id {} -ErrorAction SilentlyContinue\n", pid));
    s.push_str("while ($p -and -not $p.HasExited) { Start-Sleep -Milliseconds 200; $p.Refresh() }\n");
    mark(&mut s, "app exited");
    s.push_str("Start-Sleep -Milliseconds 500\n");
    s.push_str("try {\n");
    s.push_str(install_cmd);
    s.push_str("\n} catch { }\n");
    mark(&mut s, "install done");
    s.push_str("Start-Sleep -Milliseconds 900\n");
    // 装完立刻拉起偶尔会被残留的文件锁挡住，失败就重试几次
    s.push_str("$ok = $false\n");
    s.push_str("for ($i = 0; $i -lt 8 -and -not $ok; $i++) {\n");
    s.push_str("  try {\n");
    s.push_str(&format!("    $c = Start-Process -FilePath '{}' -PassThru\n", exe.replace('\'', "''")));
    s.push_str("    Start-Sleep -Milliseconds 2500\n");
    s.push_str("    if ($c -and -not $c.HasExited) { $ok = $true; ");
    s.push_str(&format!("Add-Content -LiteralPath '{}' -Value (\"relaunch ok pid=$($c.Id) \" + (Get-Date -Format o))", log));
    s.push_str(" } else { ");
    s.push_str(&format!("Add-Content -LiteralPath '{}' -Value (\"relaunch exited code=$($c.ExitCode) \" + (Get-Date -Format o))", log));
    s.push_str(" }\n");
    s.push_str("  } catch { ");
    s.push_str(&format!("Add-Content -LiteralPath '{}' -Value (\"relaunch failed: $($_.Exception.Message) \" + (Get-Date -Format o))", log));
    s.push_str("; Start-Sleep -Milliseconds 1200 }\n");
    s.push_str("}\n");
    s
}

/// `-EncodedCommand` 要的是 UTF-16LE 的 base64，这样路径里有中文也不会乱码
#[cfg(target_os = "windows")]
fn encode_ps(script: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    STANDARD.encode(bytes)
}

#[cfg(target_os = "windows")]
fn powershell_exe() -> PathBuf {
    if let Ok(root) = std::env::var("SystemRoot") {
        let p = Path::new(&root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if p.exists() { return p; }
    }
    PathBuf::from("powershell")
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
    // 只用 CREATE_NO_WINDOW：加 DETACHED_PROCESS 时 PowerShell 会启动即失败，
    // 而 GUI 进程本来没有控制台，子进程不会闪窗。
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    {
        let setup = stage_setup(path)?;
        let setup_arg = setup.to_string_lossy().replace('\'', "''");
        let is_msi = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("msi"))
            .unwrap_or(false);
        // 静默安装：NSIS 走 /S，MSI 走 msiexec /qn，全程无向导
        let install_cmd = if is_msi {
            format!("  Start-Process -FilePath 'msiexec' -ArgumentList '/i','{}','/qn','/norestart' -Wait", setup_arg)
        } else {
            format!("  Start-Process -FilePath '{}' -ArgumentList '/S' -Wait", setup_arg)
        };
        let pid = std::process::id();
        let script = helper_script(&install_cmd, exe, pid, &data_dir.join("update-helper.log").to_string_lossy());
        let encoded = encode_ps(&script);
        log_line(data_dir, &format!("install: setup={} exe={} pid={}", setup.display(), exe, pid));

        let spawned = std::process::Command::new(powershell_exe())
            .args([
                "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                "-WindowStyle", "Hidden", "-EncodedCommand", encoded.as_str(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();

        if let Err(e) = spawned {
            // 没有 PowerShell 时退一步：直接静默装，装完用户手动打开
            log_line(data_dir, &format!("install: powershell 不可用（{}），直接运行安装包", e));
            std::process::Command::new(&setup)
                .arg("/S")
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| anyhow!("无法启动安装程序：{}", e))?;
        }
    }
    Ok(())
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    /// 助手脚本要带上进程号与两条路径，单引号路径里的 ' 需要转义成 ''
    #[test]
    fn helper_script_waits_for_pid_and_quotes_paths() {
        let script = helper_script(
            "  Start-Process -FilePath 'C:\\a b\\o''brien\\Crab setup.exe' -ArgumentList '/S' -Wait",
            "C:\\x\\crab.exe",
            42,
            "C:\\tmp\\helper.log",
        );
        assert!(script.contains("-Id 42"), "{}", script);
        assert!(script.contains("while ($p -and -not $p.HasExited)"), "{}", script);
        assert!(script.contains("C:\\x\\crab.exe"), "{}", script);
        assert!(script.contains("C:\\a b\\o''brien\\Crab setup.exe"), "{}", script);
        assert!(!script.contains("start \"\""), "不应该再出现 cmd 的 start");
    }

    /// -EncodedCommand 必须是 UTF-16LE 的 base64，否则中文路径会乱码
    #[test]
    fn encoded_command_roundtrips_unicode() {
        let script = helper_script(
            "  Start-Process -FilePath 'C:\\用户\\Crab 安装包.exe' -ArgumentList '/S' -Wait",
            "C:\\用户\\crab.exe",
            7,
            "C:\\tmp\\helper.log",
        );
        let bytes = STANDARD.decode(encode_ps(&script)).unwrap();
        let units: Vec<u16> = bytes.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), script);
    }
}

#[cfg(all(test, target_os = "windows"))]
mod smoke {
    use super::*;
    use std::os::windows::process::CommandExt;

    /// 冒烟：确认 `-EncodedCommand` 传进去的脚本真的被执行到（编码错了会静默失败）
    #[test]
    fn encoded_command_actually_runs() {
        let marker = std::env::temp_dir().join(format!("crab-ps-{}.txt", uuid::Uuid::new_v4()));
        let script = format!("Set-Content -Path '{}' -Value 'ok' -Encoding utf8\n", marker.display());
        let encoded = encode_ps(&script);
        let status = std::process::Command::new(powershell_exe())
            .args([
                "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                "-WindowStyle", "Hidden", "-EncodedCommand", encoded.as_str(),
            ])
            .creation_flags(0x0800_0000)
            .status()
            .expect("无法启动 shell");
        assert!(status.success(), "shell 退出码异常：{:?}", status.code());
        let text = std::fs::read_to_string(&marker).unwrap_or_default();
        let _ = std::fs::remove_file(&marker);
        assert!(text.contains("ok"), "脚本没有真正执行，marker={:?}", text);
    }
}
