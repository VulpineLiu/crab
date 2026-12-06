use crate::db::Db;
use crate::markdown::outline;
use crate::models::{Heading, Note, NoteFilter, Settings, SyncConfig, SyncStatus, UpdateInfo};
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
    crate::updater::install(&path).map_err(|e| e.to_string())?;
    let shown = path.display().to_string();
    // 安装程序已启动，稍后退出当前进程，避免文件被占用
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        app.exit(0);
    });
    Ok(shown)
}
