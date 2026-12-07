mod commands;
mod db;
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

    tauri::Builder::default()
        .manage(AppState { db, data_dir: dir })
        .invoke_handler(tauri::generate_handler![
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
            commands::open_attachment,
            commands::reveal_path,
            commands::assets_root,
            commands::save_image,
            commands::image_data,
            commands::app_version,
            commands::check_update,
            commands::install_update,
        ])
        .run(tauri::generate_context!())
        .expect("Crab 启动失败");
}
