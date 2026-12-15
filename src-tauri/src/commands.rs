use crate::db::Db;
use crate::markdown::outline;
use crate::models::{Heading, Note, NoteCounts, NoteFilter, Settings, SyncConfig, SyncStatus, UpdateInfo};
use crate::sync;
use anyhow::Result;
use serde_json::Value;
use std::path::{Path, PathBuf};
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
    // git 在不在，界面两处（底部同步卡与设置页）必须说同一件事，
    // 所以这里把真实探测结果传进去，而不是让状态里默认当成「在」
    let git_ready = crate::gitsetup::status().available;
    sync::status(&state.db, &settings, git_ready).map_err(|e| e.to_string())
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
    if matches!(format.as_str(), "md" | "markdown") {
        // 导出 Markdown 落到「以笔记名命名的文件夹」里：正文里的图片存在应用数据目录，
        // 只写一个 .md 出去，图片链接全是断的。连图一起拷进同级的 images/，
        // 再把正文里的引用改写成相对路径，这个文件夹搬到哪、用别的编辑器打开都还有图。
        let dir = base.join(&name);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let body = copy_assets_out(&state, &note.content, &dir, "images/")?;
        let path = dir.join(format!("{}.md", name));
        std::fs::write(&path, body).map_err(|e| e.to_string())?;
        return Ok(path.to_string_lossy().to_string());
    }
    let body = match format.as_str() {
        "txt" => regex::Regex::new(r"[#*`>_~]").unwrap().replace_all(&note.content, "").to_string(),
        "html" => format!(
            "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{}</title></head><body><pre>{}</pre></body></html>",
            html_escape(&note.title), html_escape(&note.content)
        ),
        other => return Err(format!("不支持的导出格式：{}", other)),
    };
    let path = base.join(format!("{}.{}", name, format));
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

/// 导出整个分类：zip 里每篇笔记一个文件夹（`名字/名字.md` + `名字/images/`），
/// 这样同名笔记的图片不会互相覆盖，解压出来也能直接双击看。
#[tauri::command(async)]
pub fn export_category(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    filter: NoteFilter,
    name: String,
) -> Result<String, String> {
    let notes = state.db.list_notes(&filter).map_err(|e| e.to_string())?;
    if notes.is_empty() { return Err("这个分类下没有笔记可以导出".into()); }
    // 分类名可能是标签「技术/Rust」，直接拼路径会跑到子目录里去，先过一遍 safe_name
    let out = app
        .path()
        .document_dir()
        .map_err(|e| e.to_string())?
        .join("Crab Exports")
        .join(format!("{}.zip", safe_name(&name)));
    write_category_zip(&state, &notes, &out)?;
    Ok(out.to_string_lossy().to_string())
}

/// 把一批笔记打成 zip：每篇一个文件夹（`名字/名字.md` + `名字/images/`）。
///
/// 分文件夹是因为图片按名字放在共享的 assets 目录里，两篇笔记可能有同名图片；
/// 各自一个目录就不会互相覆盖，解压出来也是双击 md 就能看图的结构。
fn write_category_zip(state: &AppState, notes: &[Note], out: &Path) -> Result<(), String> {
    use std::io::Write as _;
    use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

    if let Some(parent) = out.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let root = assets_dir(state);
    let mut used: Vec<String> = Vec::new();
    for note in notes {
        let stem = safe_name(&note.title);
        // 标题撞车的笔记分开存，否则后写的把前一个盖掉
        let mut dir = stem.clone();
        let mut n = 2;
        while used.contains(&dir) { dir = format!("{}-{}", stem, n); n += 1; }
        used.push(dir.clone());

        let body = rewrite_assets(&note.content, "images/");
        zip.start_file(format!("{}/{}.md", dir, dir), opts).map_err(|e| e.to_string())?;
        zip.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
        for rel in asset_refs(&note.content) {
            let image = &rel["assets/".len()..];
            let bytes = match std::fs::read(root.join(image)) { Ok(b) => b, Err(_) => continue };
            zip.start_file(format!("{}/images/{}", dir, image), opts).map_err(|e| e.to_string())?;
            zip.write_all(&bytes).map_err(|e| e.to_string())?;
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// 弹出系统文件选择框让用户挑 Markdown，读进来变成笔记。
///
/// 选择框放在 Rust 侧而不是前端插件里：这个应用没有 capabilities 文件，
/// 插件命令会被权限层挡掉；`app.dialog()` 直接调，行为也更好控制。
#[tauri::command(async)]
pub fn import_markdown(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<ImportReport, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = match app
        .dialog()
        .file()
        .add_filter("Markdown", &["md", "markdown"])
        .blocking_pick_files()
    {
        Some(list) => list,
        None => return Ok(ImportReport::default()),
    };
    let mut report = ImportReport::default();
    for picked_path in picked {
        let path = picked_path.into_path().map_err(|e| e.to_string())?;
        match import_one(&state, &path) {
            Ok(()) => report.imported += 1,
            Err(e) => report.failed.push(format!("{}：{}", file_label(&path), e)),
        }
    }
    Ok(report)
}

/// 单个 Markdown 文件的导入：正文 + 同目录的图片一起收进来。
///
/// 图片复制进应用 assets 目录，正文引用改写成 `assets/xxx`——
/// 只有这样才能被 Git 同步带上，换设备也还能看到图。
fn import_one(state: &AppState, path: &PathBuf) -> Result<(), String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("读取失败：{}", e))?;
    let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let fallback = format!("import-{}", uuid::Uuid::new_v4());
    let mut fm = crate::markdown::parse_importable(&raw, &fallback);
    if fm.body.trim().is_empty() { return Err("文件是空的".into()); }

    let mut seen: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for rel in image_refs(&fm.body) {
        let from = dir.join(&rel);
        if !from.is_file() { continue; }
        let name = seen.entry(rel.clone()).or_insert_with(|| {
            // 图片名可能重复（不同子目录里都叫 cover.png），按内容去重后另存
            let ext = normalize_ext(from.extension().and_then(|e| e.to_str()).unwrap_or("png"));
            format!("{}.{}", uuid::Uuid::new_v4(), ext)
        }).clone();
        let to = assets_dir(state).join(&name);
        if !to.exists() {
            std::fs::create_dir_all(assets_dir(state)).map_err(|e| e.to_string())?;
            std::fs::copy(&from, &to).map_err(|e| format!("图片导入失败：{}", e))?;
        }
        fm.body = fm.body.replace(rel.as_str(), &format!("assets/{}", name));
    }
    // 外部文件带来的标题可能带 `#`，正文里也常重复一遍首个一级标题，交给 db 统一
    if fm.title.trim().is_empty() { fm.title = crate::markdown::title_of(&fm.body); }
    state.db.upsert_from_sync(&fm).map_err(|e| e.to_string())?;
    Ok(())
}

fn file_label(path: &PathBuf) -> String {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string()
}

/// 抓出正文引用的本地图片，按出现顺序去重。
///
/// 只管相对路径：`http(s)://` 外链本来就能显示，`data:` 内联图已经在正文里，
/// 两者都不必跟着文件走。应用内的笔记用 `assets/xxx.png`，磁盘上的 Markdown
/// 常见 `images/xxx.jpg`、`./pic.png`，导入时都得认出来。
fn image_refs(content: &str) -> Vec<String> {
    let re = match regex::Regex::new(r"!\[[^\]]*\]\(\s*<?([^)\s>]+)") { Ok(r) => r, Err(_) => return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for cap in re.captures_iter(content) {
        let rel = cap[1].trim().trim_start_matches("./");
        // 含冒号的是 URL / data URI，开头的 / 是绝对路径，# 是站内锚点
        if rel.is_empty() || rel.contains(':') || rel.starts_with('/') || rel.starts_with('#') { continue; }
        if !out.iter().any(|x| x == rel) { out.push(rel.to_string()); }
    }
    out
}

/// 其中属于应用 assets 目录的那部分：导出时要从数据目录把图拷出来
fn asset_refs(content: &str) -> Vec<String> {
    image_refs(content).into_iter().filter(|r| r.starts_with("assets/")).collect()
}

/// 把正文里的 `assets/x.png` 换成导出用的相对路径前缀
fn rewrite_assets(content: &str, prefix: &str) -> String {
    let mut body = content.to_string();
    for rel in asset_refs(content) {
        body = body.replace(rel.as_str(), &format!("{}{}", prefix, &rel["assets/".len()..]));
    }
    body
}

/// 把引用的图片拷进 `<dir>/images/`，返回改写后的正文
fn copy_assets_out(state: &AppState, content: &str, dir: &PathBuf, prefix: &str) -> Result<String, String> {
    let refs = asset_refs(content);
    if refs.is_empty() { return Ok(content.to_string()); }
    std::fs::create_dir_all(dir.join("images")).map_err(|e| e.to_string())?;
    let src = assets_dir(state);
    for rel in &refs {
        let image = &rel["assets/".len()..];
        let from = src.join(image);
        if !from.is_file() { continue; }
        std::fs::copy(&from, dir.join("images").join(image)).map_err(|e| e.to_string())?;
    }
    Ok(rewrite_assets(content, prefix))
}

#[derive(serde::Serialize, Default)]
pub struct ImportReport {
    pub imported: usize,
    pub failed: Vec<String>,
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

/// git 环境现状：路径、版本、缺失时该走哪个安装通道。设置页用它决定要不要给按钮
#[tauri::command]
pub fn git_status() -> crate::gitsetup::GitStatus {
    crate::gitsetup::status()
}

/// 装上 git（mac 走 Homebrew，Windows 走 winget）。
/// 阻塞几分钟是意料之中的，所以标记成 async：Tauri 会把它丢到工作线程，界面不卡
#[tauri::command(async)]
pub fn install_git(state: State<'_, AppState>) -> Result<crate::gitsetup::GitStatus, String> {
    crate::gitsetup::install(&state.data_dir)?;
    Ok(crate::gitsetup::status())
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
    // 命令是 async 的，这段下载跑在工作线程上，界面不卡；
    // 按钮期间的「正在安装…」文案由前端负责
    let path = crate::updater::download_asset(&settings, &state.data_dir, &asset).map_err(|e| e.to_string())?;
    crate::updater::install(&path, &state.data_dir).map_err(|e| e.to_string())?;
    let shown = path.display().to_string();
    // 安装程序已启动，稍后退出当前进程，避免文件被占用
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        app.exit(0);
    });
    Ok(shown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;
    use uuid::Uuid;

    fn temp_state() -> AppState {
        let dir = std::env::temp_dir().join(format!("crab-import-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        AppState { db: Db::open(&dir.join("crab.db")).unwrap(), data_dir: dir }
    }

    /// 用户真实场景：磁盘上「一篇 md + 一个 images 目录」，md 里用相对路径引图。
    /// 这种文件没有 frontmatter，以前直接报错导入不了；现在要连图一起收进库。
    #[test]
    fn import_plain_markdown_brings_images_into_assets() {
        let state = temp_state();
        let src = std::env::temp_dir().join(format!("crab-md-{}", Uuid::new_v4()));
        std::fs::create_dir_all(src.join("images")).unwrap();
        std::fs::write(
            src.join("罗曼首批图像.md"),
            "# 罗曼首批图像\n\n![合集](images/roman.jpg)\n\n再来一张 ![同图](images/roman.jpg)\n\n外链不动它 ![web](https://x.com/a.png)\n",
        ).unwrap();
        std::fs::write(src.join("images/roman.jpg"), b"\xff\xd8\xff\xe0fakejpeg").unwrap();

        import_one(&state, &src.join("罗曼首批图像.md")).unwrap();

        let notes = state.db.list_notes(&NoteFilter { kind: "notes".into(), tag: None }).unwrap();
        assert_eq!(notes.len(), 1, "应该导入一篇：{}", notes.len());
        let note = &notes[0];
        assert_eq!(note.title, "罗曼首批图像");
        assert!(note.content.contains("assets/"), "图片引用要改写成 assets/：{}", note.content);
        assert!(!note.content.contains("images/roman.jpg"), "原来的相对路径该被换掉：{}", note.content);
        assert!(note.content.contains("https://x.com/a.png"), "外链保持原样：{}", note.content);

        // 同一张图被引用两次，只落一份文件
        let copied: Vec<_> = std::fs::read_dir(state.data_dir.join("assets")).unwrap()
            .filter_map(|e| e.ok()).collect();
        assert_eq!(copied.len(), 1, "重复引用不该拷出多份：{}", copied.len());
        let name = copied[0].file_name().to_string_lossy().to_string();
        assert!(name.ends_with(".jpg"), "扩展名要保留：{}", name);
        assert_eq!(std::fs::read(copied[0].path()).unwrap(), b"\xff\xd8\xff\xe0fakejpeg");

        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    /// 缺图不能拖垮导入：正文照常入库，只是那张图没了
    #[test]
    fn import_survives_missing_image_file() {
        let state = temp_state();
        let src = std::env::temp_dir().join(format!("crab-md-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("broken.md"), "# 断链\n\n![没这张](images/nope.png)\n").unwrap();

        import_one(&state, &src.join("broken.md")).unwrap();
        let notes = state.db.list_notes(&NoteFilter { kind: "notes".into(), tag: None }).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].content.contains("images/nope.png"), "找不到的图保留原引用：{}", notes[0].content);

        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    /// 导出的 Markdown 必须自带图片：单文件出去会断链
    #[test]
    fn export_markdown_writes_a_folder_with_images() {
        let state = temp_state();
        let note = state.db.create_note().unwrap();
        std::fs::write(state.data_dir.join("assets").join("p1.png"), b"png-bytes").unwrap();
        let updated = state.db.update_note(&note.id, serde_json::json!({
            "title": "带图笔记",
            "content": "# 带图笔记\n\n![一张](assets/p1.png)\n",
        })).unwrap();
        assert_eq!(updated.title, "带图笔记");

        let out = std::env::temp_dir().join(format!("crab-exp-{}", Uuid::new_v4()));
        let dir = out.join("带图笔记");
        std::fs::create_dir_all(&dir).unwrap();
        let body = copy_assets_out(&state, &updated.content, &dir, "images/").unwrap();

        assert!(body.contains("](images/p1.png)"), "正文引用要改写成 images/：{}", body);
        assert!(dir.join("images/p1.png").is_file(), "图片要跟着导出");
        assert_eq!(std::fs::read(dir.join("images/p1.png")).unwrap(), b"png-bytes");

        let _ = std::fs::remove_dir_all(&out);
        let _ = std::fs::remove_dir_all(&state.data_dir);
    }

    /// zip 是分类导出的交付物，结构必须能解压出「md + 同名 images 目录」，
    /// 而且引用要改成相对路径——这是用户解压后双击就能看图的前提
    #[test]
    fn category_zip_contains_note_and_its_images() {
        use zip::ZipArchive;

        let state = temp_state();
        std::fs::write(state.data_dir.join("assets").join("a1.png"), b"img-1").unwrap();
        std::fs::write(state.data_dir.join("assets").join("a2.png"), b"img-2").unwrap();
        let n1 = state.db.create_note().unwrap();
        state.db.update_note(&n1.id, serde_json::json!({ "title": "同名", "content": "# 同名\n\n![](assets/a1.png)\n" })).unwrap();
        let n2 = state.db.create_note().unwrap();
        state.db.update_note(&n2.id, serde_json::json!({ "title": "同名", "content": "# 同名\n\n![](assets/a2.png)\n" })).unwrap();

        let notes = state.db.list_notes(&NoteFilter { kind: "notes".into(), tag: None }).unwrap();
        let out = state.data_dir.join("分类.zip");
        write_category_zip(&state, &notes, &out).unwrap();

        let mut zip = ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut entries: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_string()).collect();
        entries.sort();
        assert_eq!(entries.len(), 4, "两篇笔记 + 两张图：{:?}", entries);
        assert!(entries.iter().any(|e| e == "同名/同名.md"), "{:?}", entries);
        assert!(entries.iter().any(|e| e == "同名-2/同名-2.md"), "重名笔记要分开存：{:?}", entries);
        assert!(entries.iter().any(|e| e.ends_with("/images/a1.png")), "{:?}", entries);

        // 正文里的引用改成 images/，解压后可直接显示
        // 两篇同名笔记谁占「同名」目录取决于排序，只校验共同的改写规则
        let mut md = String::new();
        zip.by_name("同名/同名.md").unwrap().read_to_string(&mut md).unwrap();
        assert!(md.contains("](images/a"), "md 里的引用没改写：{}", md);
        assert!(!md.contains("assets/"), "不该留下应用内部路径：{}", md);

        let _ = std::fs::remove_dir_all(&state.data_dir);
    }
}
