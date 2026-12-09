use crate::markdown::{extract_tags, title_of, word_count};
use crate::models::{Frontmatter, Note, NoteCounts, NoteFilter, Settings, Tag};
use anyhow::{anyhow, Result};
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::Deserialize;
use std::sync::Mutex;
use uuid::Uuid;

pub struct Db(pub Mutex<Connection>);

/// 新标签的取色盘：按名字散列取色，同名标签颜色始终一致
const TAG_COLORS: [&str; 8] = [
    "#df6b3c", "#2c4f9e", "#3b7a4b", "#8f6fd6",
    "#c2412d", "#a87f0c", "#2b7a78", "#b0567a",
];

fn tag_color(name: &str) -> &'static str {
    TAG_COLORS[name.chars().fold(0usize, |a, c| a.wrapping_add(c as usize)) % TAG_COLORS.len()]
}

/// 保证标签表里有这些名字（正文里手打的标签也要能在侧边栏看到）
fn ensure_tag_rows(conn: &rusqlite::Connection, names: &[String]) -> Result<()> {
    for name in names {
        let clean = name.trim();
        if clean.is_empty() { continue; }
        conn.execute(
            "INSERT OR IGNORE INTO tags(name,icon,pinned,color) VALUES(?1,'',0,?2)",
            params![clean, tag_color(clean)],
        )?;
    }
    Ok(())
}

#[derive(Debug, Deserialize, Default)]
struct NotePatch {
    title: Option<String>,
    content: Option<String>,
    tags: Option<Vec<String>>,
    pinned: Option<bool>,
    archived: Option<bool>,
    trashed: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
struct TagPatch {
    name: Option<String>,
    icon: Option<String>,
    pinned: Option<bool>,
    color: Option<String>,
}

impl Db {
    pub fn open(path: &std::path::Path) -> Result<Self> {
        if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS notes (
               id TEXT PRIMARY KEY, title TEXT NOT NULL DEFAULT '', content TEXT NOT NULL DEFAULT '',
               tags TEXT NOT NULL DEFAULT '[]', pinned INTEGER NOT NULL DEFAULT 0,
               archived INTEGER NOT NULL DEFAULT 0, trashed INTEGER NOT NULL DEFAULT 0,
               created_at TEXT NOT NULL, updated_at TEXT NOT NULL, device_id TEXT NOT NULL,
               word_count INTEGER NOT NULL DEFAULT 0, deleted INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS notes_updated ON notes(updated_at DESC);
             CREATE TABLE IF NOT EXISTS tags (
               name TEXT PRIMARY KEY, icon TEXT NOT NULL DEFAULT '', pinned INTEGER NOT NULL DEFAULT 0,
               color TEXT NOT NULL DEFAULT '#df6b3c'
             );
             CREATE TABLE IF NOT EXISTS sync_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS conflicts (
               id TEXT PRIMARY KEY, note_id TEXT NOT NULL, note_title TEXT NOT NULL,
               local_content TEXT NOT NULL, remote_content TEXT NOT NULL, created_at TEXT NOT NULL
             );",
        )?;
        Ok(Self(Mutex::new(conn)))
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.0.lock().map_err(|_| anyhow!("数据库锁被占用"))
    }

    fn row_to_note(row: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
        let tags_json: String = row.get("tags")?;
        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
        Ok(Note {
            id: row.get("id")?, title: row.get("title")?, content: row.get("content")?,
            tags, pinned: row.get::<_, i64>("pinned")? != 0,
            archived: row.get::<_, i64>("archived")? != 0,
            trashed: row.get::<_, i64>("trashed")? != 0,
            created_at: row.get("created_at")?, updated_at: row.get("updated_at")?,
            device_id: row.get("device_id")?, word_count: row.get("word_count")?,
        })
    }

    const SELECT: &'static str = "SELECT id,title,content,tags,pinned,archived,trashed,created_at,updated_at,device_id,word_count FROM notes";

    pub fn list_notes(&self, filter: &NoteFilter) -> Result<Vec<Note>> {
        let conn = self.conn()?;
        let (sql, param): (String, Option<String>) = match filter.kind.as_str() {
            "pinned" => (format!("{} WHERE deleted=0 AND trashed=0 AND archived=0 AND pinned=1 ORDER BY updated_at DESC", Self::SELECT), None),
            "archived" => (format!("{} WHERE deleted=0 AND trashed=0 AND archived=1 ORDER BY updated_at DESC", Self::SELECT), None),
            "trash" => (format!("{} WHERE deleted=0 AND trashed=1 ORDER BY updated_at DESC", Self::SELECT), None),
            "tag" => (
                format!("{} WHERE deleted=0 AND trashed=0 AND archived=0 AND EXISTS (SELECT 1 FROM json_each(notes.tags) WHERE value=?1) ORDER BY pinned DESC, updated_at DESC", Self::SELECT),
                filter.tag.clone(),
            ),
            _ => (format!("{} WHERE deleted=0 AND trashed=0 AND archived=0 ORDER BY pinned DESC, updated_at DESC", Self::SELECT), None),
        };
        let mut stmt = conn.prepare(&sql)?;
        let rows = if let Some(tag) = param {
            stmt.query_map(params![tag], Self::row_to_note)?
        } else {
            stmt.query_map([], Self::row_to_note)?
        };
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    /// 侧边栏计数：四个入口各自一条 SQL，口径与对应的列表查询完全一致
    pub fn note_counts(&self) -> Result<NoteCounts> {
        let conn = self.conn()?;
        let one = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
        Ok(NoteCounts {
            notes: one("SELECT COUNT(*) FROM notes WHERE deleted=0 AND trashed=0 AND archived=0")?,
            pinned: one("SELECT COUNT(*) FROM notes WHERE deleted=0 AND trashed=0 AND archived=0 AND pinned=1")?,
            archived: one("SELECT COUNT(*) FROM notes WHERE deleted=0 AND trashed=0 AND archived=1")?,
            trash: one("SELECT COUNT(*) FROM notes WHERE deleted=0 AND trashed=1")?,
        })
    }

    pub fn all_notes(&self) -> Result<Vec<Note>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!("{} ORDER BY updated_at DESC", Self::SELECT))?;
        let rows = stmt.query_map([], Self::row_to_note)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    pub fn get_note(&self, id: &str) -> Result<Option<Note>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!("{} WHERE id=?1 AND deleted=0", Self::SELECT))?;
        let mut rows = stmt.query_map([id], Self::row_to_note)?;
        match rows.next() { Some(r) => Ok(Some(r?)), None => Ok(None) }
    }

    pub fn create_note(&self) -> Result<Note> {
        let now = Utc::now().to_rfc3339();
        let note = Note {
            id: Uuid::new_v4().to_string(), title: "无标题笔记".into(), content: String::new(),
            tags: vec![], pinned: false, archived: false, trashed: false,
            created_at: now.clone(), updated_at: now, device_id: device_id(), word_count: 0,
        };
        self.insert_note(&note)?;
        Ok(note)
    }

    pub fn insert_note(&self, n: &Note) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO notes (id,title,content,tags,pinned,archived,trashed,created_at,updated_at,device_id,word_count,deleted)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,0)",
            params![n.id, n.title, n.content, serde_json::to_string(&n.tags)?, n.pinned as i64,
                n.archived as i64, n.trashed as i64, n.created_at, n.updated_at, n.device_id, n.word_count],
        )?;
        ensure_tag_rows(&conn, &n.tags)?;
        Ok(())
    }

    pub fn update_note(&self, id: &str, patch: serde_json::Value) -> Result<Note> {
        let mut note = self.get_note(id)?.ok_or_else(|| anyhow!("笔记不存在"))?;
        let p: NotePatch = serde_json::from_value(patch)?;
        // 标签是独立元数据：显式传入时以传入为准（标签栏增删），
        // 否则从正文里的 #tag 推导（用户手打标签的兼容路径）
        let explicit_tags = p.tags.map(|t| crate::markdown::normalize_tags(&t));
        if let Some(c) = p.content { note.content = c; }
        if let Some(t) = p.title { note.title = t; }
        if let Some(v) = p.pinned { note.pinned = v; }
        if let Some(v) = p.archived { note.archived = v; }
        if let Some(v) = p.trashed { note.trashed = v; }
        note.title = title_of(&note.content);
        note.tags = match explicit_tags {
            Some(t) => t,
            None => {
                // 只改了正文：保留标签栏里手动加过的标签，再并入正文里新出现的 #tag。
                // 直接用正文重新推导会把「标签栏加的、正文里没写」的标签冲掉。
                let mut merged = note.tags.clone();
                for t in extract_tags(&note.content) {
                    if !merged.iter().any(|x| x == &t) { merged.push(t); }
                }
                merged
            }
        };
        note.word_count = word_count(&note.content);
        note.updated_at = Utc::now().to_rfc3339();
        let conn = self.conn()?;
        conn.execute(
            "UPDATE notes SET title=?2,content=?3,tags=?4,pinned=?5,archived=?6,trashed=?7,updated_at=?8,word_count=?9 WHERE id=?1",
            params![id, note.title, note.content, serde_json::to_string(&note.tags)?, note.pinned as i64,
                note.archived as i64, note.trashed as i64, note.updated_at, note.word_count],
        )?;
        // 正文里写出来的标签也要出现在侧边栏标签列表里
        ensure_tag_rows(&conn, &note.tags)?;
        Ok(note)
    }

    pub fn flag(&self, id: &str, field: &str) -> Result<Option<Note>> {
        let allowed = ["pinned", "archived"];
        if !allowed.contains(&field) { return Err(anyhow!("非法字段")); }
        let conn = self.conn()?;
        conn.execute(&format!("UPDATE notes SET {field}=NOT {field}, updated_at=?2 WHERE id=?1 AND deleted=0"), params![id, Utc::now().to_rfc3339()])?;
        drop(conn);
        self.get_note(id)
    }

    pub fn soft_delete(&self, id: &str, trashed: bool) -> Result<()> {
        let conn = self.conn()?;
        conn.execute("UPDATE notes SET trashed=?2, updated_at=?3 WHERE id=?1 AND deleted=0",
            params![id, trashed as i64, Utc::now().to_rfc3339()])?;
        Ok(())
    }

    /// 彻底删除保留墓碑记录，供 Git 同步传播删除
    pub fn purge(&self, id: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute("UPDATE notes SET deleted=1, trashed=1, updated_at=?2 WHERE id=?1",
            params![id, Utc::now().to_rfc3339()])?;
        Ok(())
    }

    pub fn search(&self, query: &str) -> Result<Vec<Note>> {
        let q = format!("%{}%", query.trim().replace('%', "\\%"));
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "{} WHERE deleted=0 AND trashed=0 AND (title LIKE ?1 ESCAPE '\\' OR content LIKE ?1 ESCAPE '\\' OR tags LIKE ?1 ESCAPE '\\') ORDER BY updated_at DESC LIMIT 200",
            Self::SELECT))?;
        let rows = stmt.query_map([q], Self::row_to_note)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    // ---- 标签 ----

    pub fn list_tags(&self) -> Result<Vec<Tag>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT t.name,t.icon,t.pinned,t.color,
                    (SELECT COUNT(*) FROM notes n
                      WHERE n.deleted=0 AND n.trashed=0 AND n.archived=0
                        AND EXISTS (SELECT 1 FROM json_each(n.tags) WHERE value=t.name)) AS counted
             FROM tags t ORDER BY t.pinned DESC, t.name",
        )?;
        let rows = stmt.query_map([], |r| Ok(Tag {
            name: r.get("name")?, icon: r.get("icon")?, pinned: r.get::<_, i64>("pinned")? != 0,
            color: r.get("color")?, count: r.get("counted")?,
        }))?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    /// 新建标签（标签是独立元数据，可以没有笔记就存在）
    pub fn create_tag(&self, name: &str) -> Result<Option<Tag>> {
        let clean = name.trim().trim_start_matches('#').trim();
        if clean.is_empty() { return Ok(None); }
        if clean.chars().any(|c| c.is_whitespace()) {
            return Err(anyhow!("标签名不能包含空格"));
        }
        let color = tag_color(clean);
        {
            let conn = self.conn()?;
            conn.execute(
                "INSERT OR IGNORE INTO tags(name,icon,pinned,color) VALUES(?1,'',0,?2)",
                params![clean, color],
            )?;
        }
        self.list_tags()?.into_iter().find(|t| t.name == clean).map(Ok).transpose()
    }

    pub fn update_tag(&self, name: &str, patch: serde_json::Value) -> Result<Option<Tag>> {
        let p: TagPatch = serde_json::from_value(patch)?;
        let new_name = p.name.clone().unwrap_or_else(|| name.to_string()).trim().trim_start_matches('#').to_string();
        {
            let conn = self.conn()?;
            let exists: i64 = conn.query_row("SELECT COUNT(*) FROM tags WHERE name=?1", [name], |r| r.get(0))?;
            if exists == 0 { return Ok(None); }
        }
        if !new_name.is_empty() && new_name != name {
            let re = regex::Regex::new(&format!(r"(^|\s)#{}", regex::escape(name)))?;
            let replacement = format!("$1#{}", new_name);
            let prefix = format!("{}/", name);
            // 只改「带着这个标签」的笔记：标签存在元数据里，不能靠正文重新推导，
            // 否则会把同篇笔记里的其它标签一起冲掉
            for mut n in self.all_notes()? {
                let touched = n.tags.iter().any(|t| t == name || t.starts_with(&prefix));
                if !touched { continue; }
                n.tags = n.tags.iter().map(|t| {
                    if t == name {
                        new_name.clone()
                    } else if let Some(rest) = t.strip_prefix(&prefix) {
                        format!("{}/{}", new_name, rest)
                    } else {
                        t.clone()
                    }
                }).collect();
                // 正文里手打过的 #旧标签 一并改名，避免下次编辑正文时旧标签复活
                n.content = re.replace_all(&n.content, replacement.as_str()).to_string();
                n.updated_at = Utc::now().to_rfc3339();
                let conn = self.conn()?;
                conn.execute("UPDATE notes SET content=?2,tags=?3,updated_at=?4 WHERE id=?1",
                    params![n.id, n.content, serde_json::to_string(&n.tags)?, n.updated_at])?;
            }
            let conn = self.conn()?;
            // 目标标签已存在时做合并，先删掉旧行避免主键冲突
            conn.execute("DELETE FROM tags WHERE name=?1", params![new_name])?;
            conn.execute("UPDATE tags SET name=?2 WHERE name=?1", params![name, new_name])?;
        }
        let conn = self.conn()?;
        conn.execute("UPDATE tags SET icon=COALESCE(?2,icon), pinned=COALESCE(?3,pinned), color=COALESCE(?4,color) WHERE name=?1",
            params![new_name, p.icon, p.pinned.map(|v| v as i64), p.color])?;
        drop(conn);
        self.list_tags()?.into_iter().find(|t| t.name == new_name).map(Ok).transpose()
    }

    pub fn delete_tag(&self, name: &str) -> Result<()> {
        let re = regex::Regex::new(&format!(r"(?:^|\s)#{}", regex::escape(name)))?;
        let prefix = format!("{}/", name);
        for mut n in self.all_notes()? {
            let had = n.tags.iter().any(|t| t == name || t.starts_with(&prefix));
            if !had && !re.is_match(&n.content) { continue; }
            // 保留其它标签，只摘掉被删除的这个（含子标签）
            n.tags.retain(|t| t != name && !t.starts_with(&prefix));
            n.content = re.replace_all(&n.content, "").to_string();
            let conn = self.conn()?;
            conn.execute("UPDATE notes SET content=?2,tags=?3,updated_at=?4 WHERE id=?1",
                params![n.id, n.content, serde_json::to_string(&n.tags)?, Utc::now().to_rfc3339()])?;
        }
        let conn = self.conn()?;
        conn.execute("DELETE FROM tags WHERE name=?1", [name])?;
        Ok(())
    }

    /// 一次性把正文里写到的 #标签 并入已保存的标签（只增不减），
    /// 让老笔记的标签栏、笔记列表、侧边栏标签立刻和正文一致。
    pub fn backfill_content_tags(&self) -> Result<()> {
        if self.state_get("tags_backfill")?.is_some() { return Ok(()); }
        for mut n in self.all_notes()? {
            let mut changed = false;
            for t in extract_tags(&n.content) {
                if !n.tags.iter().any(|x| x == &t) { n.tags.push(t); changed = true; }
            }
            if !changed { continue; }
            let conn = self.conn()?;
            // 不动 updated_at：这只是一次本地补全，不该让同步误以为内容有更新
            conn.execute("UPDATE notes SET tags=?2 WHERE id=?1",
                params![n.id, serde_json::to_string(&n.tags)?])?;
            ensure_tag_rows(&conn, &n.tags)?;
        }
        self.state_set("tags_backfill", "1")?;
        Ok(())
    }

    pub fn seed_tags(&self) -> Result<()> {
        let conn = self.conn()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM tags", [], |r| r.get(0))?;
        if count > 0 { return Ok(()); }
        for (name, icon, color) in [
            ("工作", "▣", "#2c4f9e"), ("阅读", "◈", "#3b7a4b"),
            ("灵感", "✦", "#8f6fd6"), ("生活", "◇", "#c2412d"),
        ] {
            conn.execute("INSERT OR IGNORE INTO tags(name,icon,pinned,color) VALUES(?1,?2,0,?3)", params![name, icon, color])?;
        }
        Ok(())
    }

    // ---- 设置 / 同步状态 ----

    pub fn state_get(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT value FROM sync_state WHERE key=?1")?;
        let mut rows = stmt.query([key])?;
        match rows.next()? { Some(r) => Ok(Some(r.get(0)?)), None => Ok(None) }
    }

    pub fn state_set(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute("INSERT INTO sync_state(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value])?;
        Ok(())
    }

    pub fn settings(&self) -> Result<Settings> {
        match self.state_get("settings")? {
            Some(v) => Ok(serde_json::from_str(&v).unwrap_or_default()),
            None => Ok(Settings::default()),
        }
    }

    pub fn update_settings(&self, patch: serde_json::Value) -> Result<Settings> {
        let cur = serde_json::to_value(self.settings()?)?;
        let mut merged = match cur { serde_json::Value::Object(m) => m, _ => serde_json::Map::new() };
        if let serde_json::Value::Object(p) = patch {
            for (k, v) in p { merged.insert(k, v); }
        }
        let next: Settings = serde_json::from_value(serde_json::Value::Object(merged))?;
        self.state_set("settings", &serde_json::to_string(&next)?)?;
        Ok(next)
    }

    /// 从 Git 文件写回本地库。返回 true 表示发生了变更。
    pub fn upsert_from_sync(&self, fm: &Frontmatter) -> Result<bool> {
        if let Some(mut n) = self.get_note(&fm.id)? {
            if n.updated_at == fm.updated_at { return Ok(false); }
            n.title = fm.title.clone();
            n.content = fm.body.clone();
            n.tags = fm.tags.clone();
            n.pinned = fm.pinned;
            n.archived = fm.archived;
            n.trashed = fm.deleted;
            n.updated_at = fm.updated_at.clone();
            n.device_id = fm.device_id.clone();
            n.word_count = word_count(&n.content);
            let conn = self.conn()?;
            conn.execute("UPDATE notes SET title=?2,content=?3,tags=?4,pinned=?5,archived=?6,trashed=?7,updated_at=?8,device_id=?9,word_count=?10 WHERE id=?1",
                params![n.id, n.title, n.content, serde_json::to_string(&n.tags)?, n.pinned as i64,
                    n.archived as i64, n.trashed as i64, n.updated_at, n.device_id, n.word_count])?;
            ensure_tag_rows(&conn, &n.tags)?;
            return Ok(true);
        }
        let now = Utc::now().to_rfc3339();
        let n = Note {
            id: fm.id.clone(), title: fm.title.clone(), content: fm.body.clone(), tags: fm.tags.clone(),
            pinned: fm.pinned, archived: fm.archived, trashed: fm.deleted,
            created_at: fm.updated_at.clone().is_empty().then(|| now.clone()).unwrap_or_else(|| fm.updated_at.clone()),
            updated_at: if fm.updated_at.is_empty() { now } else { fm.updated_at.clone() },
            device_id: fm.device_id.clone(), word_count: word_count(&fm.body),
        };
        self.insert_note(&n)?;
        Ok(true)
    }

    pub fn add_conflict(&self, note_id: &str, title: &str, local: &str, remote: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO conflicts(id,note_id,note_title,local_content,remote_content,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![Uuid::new_v4().to_string(), note_id, title, local, remote, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn conflicts(&self) -> Result<Vec<serde_json::Value>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT id,note_id,note_title,local_content,remote_content,created_at FROM conflicts ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |r| Ok(serde_json::json!({
            "id": r.get::<_, String>("id")?,
            "note_id": r.get::<_, String>("note_id")?,
            "title": r.get::<_, String>("note_title")?,
            "local": r.get::<_, String>("local_content")?,
            "remote": r.get::<_, String>("remote_content")?,
            "created_at": r.get::<_, String>("created_at")?,
        })))?;
        rows.collect::<Result<Vec<_>, rusqlite::Error>>().map_err(Into::into)
    }

    pub fn resolve_conflict(&self, id: &str, keep: &str) -> Result<()> {
        let conn = self.conn()?;
        let (note_id, local, remote): (String, String, String) = conn.query_row(
            "SELECT note_id,local_content,remote_content FROM conflicts WHERE id=?1", [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let chosen = if keep == "remote" { remote } else { local };
        conn.execute("UPDATE notes SET content=?2,updated_at=?3,tags=?4,word_count=?5 WHERE id=?1",
            params![note_id, chosen, Utc::now().to_rfc3339(), serde_json::to_string(&extract_tags(&chosen))?, word_count(&chosen)])?;
        conn.execute("DELETE FROM conflicts WHERE id=?1", [id])?;
        Ok(())
    }
}

pub fn device_id() -> String {
    let cached = std::env::temp_dir().join("crab-device-id");
    if let Ok(id) = std::fs::read_to_string(&cached) {
        let id = id.trim().to_string();
        if !id.is_empty() { return id; }
    }
    let id = format!("{}-{}", hostname(), Uuid::new_v4().to_string().chars().take(8).collect::<String>());
    let _ = std::fs::write(&cached, &id);
    id
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "crab".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        let path = std::env::temp_dir().join(format!("crab-db-test-{}.db", Uuid::new_v4()));
        Db::open(&path).unwrap()
    }

    /// 只改正文时，标签栏里手动加的标签不能被正文重新推导冲掉；
    /// 正文里新写的 #标签 要自动并进来，并且登记到标签表（侧边栏能看到）
    #[test]
    fn content_edit_keeps_manual_tags_and_picks_up_inline_tags() {
        let db = temp_db();
        let note = db.create_note().unwrap();
        db.update_note(&note.id, serde_json::json!({ "tags": ["手动"] })).unwrap();

        let saved = db.update_note(&note.id, serde_json::json!({
            "content": "# 标题\n\n正文里写一个#中文标签，再写一个 #inline\n"
        })).unwrap();
        assert!(saved.tags.iter().any(|t| t == "手动"), "手动标签被冲掉了：{:?}", saved.tags);
        assert!(saved.tags.iter().any(|t| t == "中文标签"), "中文紧邻的标签没认出来：{:?}", saved.tags);
        assert!(saved.tags.iter().any(|t| t == "inline"), "普通标签没认出来：{:?}", saved.tags);

        let names: Vec<String> = db.list_tags().unwrap().into_iter().map(|t| t.name).collect();
        assert!(names.contains(&"中文标签".to_string()), "标签表里没有登记正文标签：{:?}", names);
    }

    /// 显式传入标签（标签栏增删）时以传入为准
    #[test]
    fn explicit_tags_win_over_content() {
        let db = temp_db();
        let note = db.create_note().unwrap();
        db.update_note(&note.id, serde_json::json!({ "content": "# t\n\n#old\n" })).unwrap();
        let saved = db.update_note(&note.id, serde_json::json!({ "tags": ["new"] })).unwrap();
        assert_eq!(saved.tags, vec!["new".to_string()]);
    }

    /// 侧边栏计数：归档、废纸篓必须按各自的口径数出来，
    /// 不能拿「笔记列表」的结果反推（那个列表本来就不含这两类）
    #[test]
    fn counts_cover_archived_and_trash() {
        let db = temp_db();
        let live = db.create_note().unwrap();
        let pinned = db.create_note().unwrap();
        let archived = db.create_note().unwrap();
        let trashed = db.create_note().unwrap();
        let archived_and_trashed = db.create_note().unwrap();

        db.flag(&pinned.id, "pinned").unwrap();
        db.flag(&archived.id, "archived").unwrap();
        db.soft_delete(&trashed.id, true).unwrap();
        // 归档之后再丢进废纸篓：只该出现在废纸篓里，不能同时算进归档
        db.flag(&archived_and_trashed.id, "archived").unwrap();
        db.soft_delete(&archived_and_trashed.id, true).unwrap();

        let c = db.note_counts().unwrap();
        assert_eq!(c.notes, 2, "未归档未删除的笔记应为 live + pinned：{:?}", c);
        assert_eq!(c.pinned, 1, "{:?}", c);
        assert_eq!(c.archived, 1, "归档计数被废纸篓里的笔记污染了：{:?}", c);
        assert_eq!(c.trash, 2, "{:?}", c);
        assert!(db.get_note(&live.id).unwrap().is_some());
    }
    /// 侧栏标签行的计数必须和点进标签后看到的列表同口径：
    /// 归档与废纸篓里的笔记不计入，否则「计数 3、点开只有 1 篇」。
    #[test]
    fn tag_counts_only_cover_visible_notes() {
        let db = temp_db();
        let keep = db.create_note().unwrap();
        let archived = db.create_note().unwrap();
        let trashed = db.create_note().unwrap();
        for id in [&keep.id, &archived.id, &trashed.id] {
            db.update_note(id, serde_json::json!({ "tags": ["计数"] })).unwrap();
        }
        db.update_note(&archived.id, serde_json::json!({ "archived": true })).unwrap();
        db.update_note(&trashed.id, serde_json::json!({ "trashed": true })).unwrap();

        let tag = db.list_tags().unwrap().into_iter().find(|t| t.name == "计数").expect("标签要存在");
        assert_eq!(tag.count, 1, "计数应当只算可见笔记：{}", tag.count);

        // 列可见笔记时，看到的条数要和计数一致
        let visible = db.list_notes(&NoteFilter { kind: "tag".into(), tag: Some("计数".into()) }).unwrap();
        assert_eq!(visible.len() as i64, tag.count, "计数与列表条数不一致");

        // 空标签不计数（前端据此不显示）
        db.create_tag("空标签").unwrap();
        let empty = db.list_tags().unwrap().into_iter().find(|t| t.name == "空标签").unwrap();
        assert_eq!(empty.count, 0, "没有笔记的标签不该有计数");
    }
}

