use crate::db::Db;
use crate::markdown::outline;
use crate::models::{Heading, Note, NoteCounts, NoteFilter, Settings, SyncConfig, SyncStatus, UpdateInfo};
use crate::sync;
use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;
use tauri::{Manager, State};

pub struct AppState {
    pub db: Db,
    pub data_dir: PathBuf,
}

#[tauri::command]
pub fn list_notes(state: State<'_, AppState>, filter: NoteFilter) -> Result<Vec<Note>, String> {
    state.db.list_notes(&filter).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn note_counts(state: State<'_, AppState>) -> Result<NoteCounts, String> {
    state.db.note_counts().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_note(state: State<'_, AppState>, id: String) -> Result<Option<Note>, String> {
    state.db.get_note(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_note(state: State<'_, AppState>) -> Result<Note, String> {
    state.db.create_note().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_note(state: State<'_, AppState>, id: String, patch: Value) -> Result<Note, String> {
    state.db.update_note(&id, patch).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.soft_delete(&id, true).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn restore_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.soft_delete(&id, false).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn purge_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.purge(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_pin(state: State<'_, AppState>, id: String) -> Result<Option<Note>, String> {
    state.db.flag(&id, "pinned").map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_archive(state: State<'_, AppState>, id: String) -> Result<Option<Note>, String> {
    state.db.flag(&id, "archived").map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_tags(state: State<'_, AppState>) -> Result<Vec<crate::models::Tag>, String> {
    state.db.list_tags().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_tag(state: State<'_, AppState>, name: String) -> Result<Option<crate::models::Tag>, String> {
    state.db.create_tag(&name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_tag(state: State<'_, AppState>, name: String, patch: Value) -> Result<Option<crate::models::Tag>, String> {
    state.db.update_tag(&name, patch).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_tag(state: State<'_, AppState>, name: String) -> Result<(), String> {
    state.db.delete_tag(&name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn search_notes(state: State<'_, AppState>, query: String) -> Result<Vec<Note>, String> {
    state.db.search(&query).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_outline(state: State<'_, AppState>, id: String) -> Result<Vec<Heading>, String> {
    let note = state.db.get_note(&id).map_err(|e| e.to_string())?;
    Ok(note.map(|n| outline(&n.content)).unwrap_or_default())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    state.db.settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_settings(state: State<'_, AppState>, patch: Value) -> Result<Settings, String> {
    state.db.update_settings(patch).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn sync_status(state: State<'_, AppState>) -> Result<SyncStatus, String> {
    let settings = state.db.settings().map_err(|e| e.to_string())?;
    sync::status(&state.db, &settings).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn configure_sync(state: State<'_, AppState>, config: SyncConfig) -> Result<SyncStatus, String> {
    sync::configure(&state.db, &config, &state.data_dir).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn sync_now(state: State<'_, AppState>) -> Result<SyncStatus, String> {
    let settings = state.db.settings().map_err(|e| e.to_string())?;
    sync::sync_now(&state.db, &settings, &state.data_dir).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_conflicts(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    state.db.conflicts().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resolve_conflict(state: State<'_, AppState>, id: String, keep: String) -> Result<(), String> {
    state.db.resolve_conflict(&id, &keep).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn export_note(app: tauri::AppHandle, state: State<'_, AppState>, id: String, format: String) -> Result<String, String> {
    let note = state.db.get_note(&id).map_err(|e| e.to_string())?.ok_or("笔记不存在")?;
    let base = app.path().document_dir().map_err(|e| e.to_string())?.join("Crab Exports");
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let name = safe_name(&note.title);
    let body = match format.as_str() {
        "md" | "markdown" => note.content.clone(),
        "txt" => regex::Regex::new(r"[#*`>_~]").unwrap().replace_all(&note.content, "").to_string(),
        "html" => format!(
            "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{}</title></head><body><pre>{}</pre></body></html>",
            html_escape(&note.title), html_escape(&note.content)
        ),
        other => return Err(format!("不支持的导出格式：{}", other)),
    };
    let ext: &str = if format == "markdown" { "md" } else { format.as_str() };
    let path = base.join(format!("{}.{}", name, ext));
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn open_attachment(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd").args(["/C", "start", "", path.as_str()]).spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&path).spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 在文件管理器里打开并选中某个文件（导出完成后让用户立刻看到结果）
#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // explorer 只认 `/select,<路径>` 这一整段参数：交给 Command 自动加引号会被
        // 拆成两个参数而失效，用 raw_arg 原样传；路径本身用双引号包住，空格才安全
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").args(["-R", path.as_str()]).spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/* ------------------------------------------------------------------ */
/* 页内图片：本地 assets 目录 + 相对路径引用，随笔记一起同步                */
/* ------------------------------------------------------------------ */

fn assets_dir(state: &AppState) -> PathBuf {
    state.data_dir.join("assets")
}

/// 前端用 asset 协议拼绝对路径时需要的根目录
#[tauri::command]
pub fn assets_root(state: State<'_, AppState>) -> String {
    assets_dir(&state).to_string_lossy().to_string()
}

fn normalize_ext(ext: &str) -> &'static str {
    match ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "jpg",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        "svg" => "svg",
        "avif" => "avif",
        _ => "png",
    }
}

/// 保存剪贴板 / 拖拽进来的图片，返回正文里用的相对路径（assets/xxx.png）
#[tauri::command]
pub fn save_image(state: State<'_, AppState>, data: String, ext: String) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let raw = data.rsplit(',').next().unwrap_or(&data);
    let bytes = STANDARD.decode(raw.trim()).map_err(|e| format!("图片解码失败：{}", e))?;
    if bytes.is_empty() { return Err("图片内容为空".into()); }
    if bytes.len() > 40 * 1024 * 1024 { return Err("图片超过 40MB，请压缩后再插入".into()); }
    let dir = assets_dir(&state);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = format!("{}.{}", uuid::Uuid::new_v4(), normalize_ext(&ext));
    std::fs::write(dir.join(&name), bytes).map_err(|e| e.to_string())?;
    Ok(format!("assets/{}", name))
}

fn mime_of(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        _ => "image/png",
    }
}

/// 读出图片并转成 data URL（复制到剪贴板用，避免依赖资源协议）
#[tauri::command]
pub fn image_data(state: State<'_, AppState>, path: String) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let rel = path.trim().trim_start_matches("./");
    let name = rel.strip_prefix("assets/").unwrap_or(rel);
    if name.is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err("非法的图片路径".into());
    }
    let full = assets_dir(&state).join(name);
    let bytes = std::fs::read(&full).map_err(|e| format!("读取图片失败：{}", e))?;
    let ext = name.rsplit('.').next().unwrap_or("png");
    Ok(format!("data:{};base64,{}", mime_of(&normalize_ext(ext)), STANDARD.encode(bytes)))
}

fn safe_name(title: &str) -> String {
    let s: String = title.chars().map(|c| match c {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
        '\n' | '\r' => ' ',
        _ => c,
    }).take(80).collect();
    if s.trim().is_empty() { "无标题笔记".to_string() } else { s.trim().to_string() }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[tauri::command]
pub fn app_version() -> String {
    crate::updater::current_version()
}

#[tauri::command(async)]
pub fn check_update(state: State<'_, AppState>) -> Result<UpdateInfo, String> {
    let settings = state.db.settings().map_err(|e| e.to_string())?;
    crate::updater::check(&settings, &state.data_dir).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn install_update(app: tauri::AppHandle, state: State<'_, AppState>, asset: String) -> Result<String, String> {
    let settings = state.db.settings().map_err(|e| e.to_string())?;
    let path = crate::updater::asset_path(&settings, &state.data_dir, &asset).map_err(|e| e.to_string())?;
    crate::updater::install(&path, &state.data_dir).map_err(|e| e.to_string())?;
    let shown = path.display().to_string();
    // 安装程序已启动，稍后退出当前进程，避免文件被占用
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        app.exit(0);
    });
    Ok(shown)
}
