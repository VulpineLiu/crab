use crate::models::{Frontmatter, Heading, Note};
use anyhow::{anyhow, Result};
use regex::Regex;

/// 正文里的 #标签。
/// 边界：行首、空白，或中文/中文标点之后（中文写作常不留空格，`正文#标签` 也要能认出来）。
pub fn extract_tags(content: &str) -> Vec<String> {
    let re = match Regex::new(r"(?:^|[\s\p{Han}，。、；：！？（）【】《》「」『』·…—])#([\p{L}\p{N}_/\-]+)") {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut tags: Vec<String> = Vec::new();
    for cap in re.captures_iter(content) {
        let tag = cap[1].to_string();
        if !tags.contains(&tag) { tags.push(tag); }
    }
    tags
}

pub fn word_count(text: &str) -> i64 {
    let re = Regex::new(r"[\p{L}\p{N}]+").unwrap();
    re.find_iter(text).count() as i64
}

pub fn title_of(content: &str) -> String {
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("# ") {
            let t = rest.trim();
            if !t.is_empty() { return t.to_string(); }
        }
    }
    content.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().chars().take(60).collect::<String>()
}

pub fn outline(content: &str) -> Vec<Heading> {
    let re = Regex::new(r"^(#{1,6})\s+(.+)$").unwrap();
    content.lines().enumerate().filter_map(|(i, line)| {
        re.captures(line).map(|c| Heading {
            level: c[1].len(),
            text: c[2].trim().to_string(),
            line: i,
        })
    }).collect()
}

fn q(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string())
}

pub fn serialize_note(note: &Note) -> String {
    let tags = note.tags.iter().map(|t| q(t)).collect::<Vec<_>>().join(", ");
    let title = note.title.clone();
    format!(
        "---\ncrab_id: {}\ncrab_title: {}\ncrab_tags: [{}]\ncrab_pinned: {}\ncrab_archived: {}\ncrab_deleted: {}\ncrab_updated: {}\ncrab_device: {}\n---\n{}\n",
        q(&note.id), q(&title), tags, note.pinned, note.archived, note.trashed, q(&note.updated_at), q(&note.device_id), note.content
    )
}

fn unquote(value: &str) -> String {
    let v = value.trim();
    if v.starts_with('"') && v.ends_with('"') && v.len() >= 2 {
        serde_json::from_str::<String>(v).unwrap_or_else(|_| v[1..v.len() - 1].to_string())
    } else {
        v.to_string()
    }
}

pub fn parse_frontmatter(raw: &str) -> Result<Frontmatter> {
    if !raw.starts_with("---") { return Err(anyhow!("缺少 frontmatter")); }
    let header_start = raw.find('\n').ok_or_else(|| anyhow!("frontmatter 格式错误"))? + 1;
    let rest = &raw[header_start..];
    let close = rest.find("\n---").ok_or_else(|| anyhow!("frontmatter 未闭合"))?;
    let header = &rest[..close];
    let body_start = header_start + close + "\n---".len();

    let mut fm = Frontmatter::default();
    for line in header.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let v = value.trim();
        match key.trim() {
            "crab_id" => fm.id = unquote(v),
            "crab_title" => fm.title = unquote(v),
            "crab_tags" => {
                let inner = v.trim_start_matches('[').trim_end_matches(']');
                fm.tags = inner.split(',').map(unquote).filter(|s| !s.is_empty()).collect();
            }
            "crab_pinned" => fm.pinned = v == "true",
            "crab_archived" => fm.archived = v == "true",
            "crab_deleted" => fm.deleted = v == "true",
            "crab_updated" => fm.updated_at = unquote(v),
            "crab_device" => fm.device_id = unquote(v),
            _ => {}
        }
    }
    if fm.id.is_empty() { return Err(anyhow!("frontmatter 缺少 crab_id")); }
    fm.body = raw.get(body_start..).unwrap_or("").trim_start_matches('\n').to_string();
    Ok(fm)
}

pub fn safe_filename(note: &Note) -> String {
    let mut base: String = note.title.chars().map(|c| match c {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
        '\n' | '\r' => ' ',
        _ => c,
    }).collect();
    if base.len() > 60 { base = base.chars().take(60).collect(); }
    format!("{}-{}.md", base.trim(), note.id)
}

/// 规范化标签列表：去掉前缀 `#`、去空白、去重、保持顺序
pub fn normalize_tags(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in list {
        let t = raw.trim().trim_start_matches('#').trim();
        if t.is_empty() { continue; }
        if !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}
