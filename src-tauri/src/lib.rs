mod chrome;
mod commands;
mod db;
mod gitsetup;
mod markdown;
mod models;
mod sync;
pub mod updater;

use commands::AppState;
use db::Db;
use std::path::PathBuf;

fn data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        return base.join("com.crab.notes");
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
        return home.join("Library").join("Application Support").join("com.crab.notes");
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let home = std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
        home.join(".local").join("share").join("com.crab.notes")
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::create_dir_all(dir.join("sync"));
    let _ = std::fs::create_dir_all(dir.join("assets"));
    let db = Db::open(&dir.join("crab.db")).expect("无法打开 Crab 数据库");
    let _ = db.seed_tags();
    let _ = db.backfill_content_tags();
    updater::cleanup_helpers(&dir);
    updater::cleanup_legacy_cache(&dir);
    // 首帧前就把标题栏刷成主题色，否则会先闪一下系统默认的白
    let theme = db.settings().map(|s| s.theme).unwrap_or_else(|_| "paper".to_string());

    let app = tauri::Builder::default()
        // 导入要弹系统文件选择框。对话框走 Rust 侧的 app.dialog()，
        // 不经前端插件命令，省掉一套 capabilities 权限声明
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState { db, data_dir: dir })
        .setup(move |app| {
            // 首帧前就把标题栏刷成主题色，避免先闪一下系统默认的白
            if let Some(win) = tauri::Manager::get_webview_window(app, "main") {
                let _ = chrome::apply(&win, &theme);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            chrome::set_window_chrome,
            commands::list_notes,
            commands::note_counts,
            commands::get_note,
            commands::create_note,
            commands::update_note,
            commands::delete_note,
            commands::restore_note,
            commands::purge_note,
            commands::toggle_pin,
            commands::toggle_archive,
            commands::list_tags,
            commands::create_tag,
            commands::update_tag,
            commands::delete_tag,
            commands::search_notes,
            commands::get_outline,
            commands::get_settings,
            commands::update_settings,
            commands::sync_status,
            commands::configure_sync,
            commands::sync_now,
            commands::list_conflicts,
            commands::resolve_conflict,
            commands::export_note,
            commands::export_category,
            commands::import_markdown,
            commands::open_attachment,
            commands::reveal_path,
            commands::assets_root,
            commands::save_image,
            commands::image_data,
            commands::git_status,
            commands::install_git,
            commands::app_version,
            commands::check_update,
            commands::install_update,
        ])
        .run(tauri::generate_context!())
        .expect("Crab 启动失败");
}
