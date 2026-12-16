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
    // 围栏代码块里的 `# 注释` 不是标题：leaf 的 blocks 解析同样区分 fence 内外，
    // 不跳过的话大纲里会混进一段假标题，点过去还跳错位置
    let mut in_fence = false;
    let mut fence_char = ' ';
    content.lines().enumerate().filter_map(|(i, line)| {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if !in_fence {
                in_fence = true;
                fence_char = trimmed.chars().next().unwrap_or('`');
            } else if trimmed.starts_with(fence_char) {
                in_fence = false;
            }
            return None;
        }
        if in_fence { return None; }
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

/// 通用 YAML 头里的 `title:` / `tags:`，供外部来源的 Markdown 用。
/// 只认这两项平铺写法，别的键（Obsidian 的 `aliases`、Jekyll 的 `date` 等）直接忽略。
fn foreign_meta(header: &str) -> (String, Vec<String>) {
    let mut title = String::new();
    let mut tags: Vec<String> = Vec::new();
    for line in header.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let v = value.trim();
        match key.trim() {
            "title" => title = unquote(v),
            "tags" | "tag" | "keywords" => {
                let inner = v.trim_start_matches('[').trim_end_matches(']');
                for part in inner.split(',') {
                    let t = unquote(part).trim().trim_start_matches('#').to_string();
                    if !t.is_empty() && !tags.contains(&t) { tags.push(t); }
                }
            }
            _ => {}
        }
    }
    (title, tags)
}

/// 导入用的宽容解析：任何 Markdown 都要能进得来。
///
/// `parse_frontmatter` 是给同步用的，没有 `crab_id` 就报错；导入外部文件时
/// 这个错误会一路冒到界面上，表现为「罗曼首批图像.md 载入失败」——那个文件
/// 是纯 Markdown，压根没有 frontmatter。导入是用户从磁盘拿东西进来，
/// 不该要求文件先长成 Crab 的形状：认得出来就照原样收，认不出来就当场建号，
/// 标题取正文第一个 `#`，标签从正文里的 `#标签` 捞。
pub fn parse_importable(raw: &str, fallback_id: &str) -> Frontmatter {
    if let Ok(fm) = parse_frontmatter(raw) { return fm; }

    // 别人家的 YAML 头：取出来当元数据，正文里不再重复出现
    let mut body = raw.to_string();
    let mut title = String::new();
    let mut tags: Vec<String> = Vec::new();
    if raw.starts_with("---") {
        if let Some(header_end) = raw[3..].find("\n---") {
            let header = &raw[3..3 + header_end];
            let (t, g) = foreign_meta(header);
            title = t;
            tags = g;
            body = raw[3 + header_end + "\n---".len()..].trim_start_matches('\n').to_string();
        }
    }
    if title.is_empty() { title = title_of(&body); }
    for t in extract_tags(&body) {
        if !tags.contains(&t) { tags.push(t); }
    }
    Frontmatter {
        id: fallback_id.to_string(),
        title,
        tags,
        pinned: false,
        archived: false,
        deleted: false,
        updated_at: String::new(),
        device_id: String::new(),
        body,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 大纲只认真正的标题：围栏代码块里的 `# 注释` 不能混进来
    #[test]
    fn outline_skips_headings_inside_fenced_code() {
        let md = "# 真标题\n\n正文\n\n```rust\n# fn fake() {}\n# 假标题\n```\n\n## 二级标题\n\n```\n# 又一个假的\n~~~\n# 还是假的\n~~~\n```\n";
        let hs = outline(md);
        let texts: Vec<&str> = hs.iter().map(|h| h.text.as_str()).collect();
        assert_eq!(texts, vec!["真标题", "二级标题"]);
        assert_eq!(hs[0].level, 1);
        assert_eq!(hs[1].level, 2);
    }

    #[test]
    fn plain_markdown_imports_without_frontmatter() {
        // 外部 Markdown 没有 frontmatter，同步用的严格解析会直接报错，
        // 导入必须照单全收：标题取正文第一个 #，id 用调用方给的兜底值
        let raw = "# 罗曼首批图像：一台巡天机器的开机首秀\n\n正文 ![合集](images/roman.jpg)\n";
        let fm = parse_importable(raw, "import-1");
        assert_eq!(fm.id, "import-1");
        assert_eq!(fm.title, "罗曼首批图像：一台巡天机器的开机首秀");
        assert!(fm.body.contains("images/roman.jpg"), "正文要原样保留：{}", fm.body);
    }

    #[test]
    fn crab_frontmatter_survives_import() {
        let note = Note {
            id: "n-1".into(), title: "带元数据的笔记".into(), content: "正文".into(),
            tags: vec!["工作".into()], pinned: true, archived: false, trashed: false,
            created_at: "2026-01-01T00:00:00+00:00".into(),
            updated_at: "2026-01-02T00:00:00+00:00".into(),
            device_id: "dev".into(), word_count: 2,
        };
        let fm = parse_importable(&serialize_note(&note), "fallback");
        assert_eq!(fm.id, "n-1", "Crab 自己导出的文件要按原 id 收回，不能重新建号");
        assert_eq!(fm.title, "带元数据的笔记");
        assert_eq!(fm.tags, vec!["工作".to_string()]);
        assert!(fm.pinned);
        assert_eq!(fm.body.trim(), "正文");
    }

    #[test]
    fn foreign_yaml_header_becomes_metadata_not_body() {
        // Obsidian / Jekyll 之类的 YAML 头：认得 title 和 tags，其余键忽略，
        // 头本身不能留在正文里（否则笔记里凭空多出一段 --- 配置）
        let raw = "---\ntitle: 外部标题\ntags: [阅读, \"技术\"]\naliases: [x]\ndate: 2026-01-01\n---\n\n正文内容\n";
        let fm = parse_importable(raw, "import-2");
        assert_eq!(fm.title, "外部标题");
        assert_eq!(fm.tags, vec!["阅读".to_string(), "技术".to_string()]);
        assert_eq!(fm.body.trim(), "正文内容");
    }

    #[test]
    fn tags_are_harvested_from_content_on_import() {
        let raw = "# 会议纪要\n\n讨论 #工作 与 #计划 两件事\n";
        let fm = parse_importable(raw, "import-3");
        assert!(fm.tags.contains(&"工作".to_string()) && fm.tags.contains(&"计划".to_string()), "{:?}", fm.tags);
    }

    #[test]
    fn empty_file_still_imports_with_fallback_title() {
        let fm = parse_importable("   \n", "import-4");
        assert_eq!(fm.id, "import-4");
        assert!(fm.body.trim().is_empty());
    }
}
