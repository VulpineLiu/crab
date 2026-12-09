use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub content: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub archived: bool,
    pub trashed: bool,
    pub created_at: String,
    pub updated_at: String,
    pub device_id: String,
    pub word_count: i64,
}

/// 侧边栏四个入口的计数。
///
/// 之前前端拿 `list_notes({kind:'notes'})` 的结果去数归档和废纸篓——那个查询本身
/// 就把这两类过滤掉了，所以两个数字永远是 0。计数必须直接问数据库。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NoteCounts {
    pub notes: i64,
    pub pinned: i64,
    pub archived: i64,
    pub trash: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    pub icon: String,
    pub pinned: bool,
    pub color: String,
    /// 该标签下可见笔记的数量。侧栏标签行要和上面的笔记分类一样带计数，
    /// 计数必须在后端算：前端拿到的列表各自带过滤条件，反推不准。
    #[serde(default)]
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_density")]
    pub density: String,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default = "default_interval")]
    pub sync_interval: i64,
    #[serde(default)]
    pub repo_url: String,
    #[serde(default = "default_branch")]
    pub branch: String,
    /// 私有仓库的用户名（留空则交给系统 git 凭据管理器）
    #[serde(default)]
    pub git_user: String,
    /// 私有仓库的访问令牌 / 密码
    #[serde(default)]
    pub git_token: String,
    /// 界面语言：zh / en
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_theme() -> String { "paper".into() }
fn default_density() -> String { "comfortable".into() }
fn default_interval() -> i64 { 15 }
fn default_language() -> String { "zh".to_string() }

fn default_branch() -> String { "main".into() }

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            density: default_density(),
            auto_sync: false,
            sync_interval: default_interval(),
            repo_url: String::new(),
            branch: default_branch(),
            git_user: String::new(),
            git_token: String::new(),
            language: default_language(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncStatus {
    pub configured: bool,
    pub repo: String,
    pub last_sync: Option<String>,
    pub pending: i64,
    pub error: Option<String>,
    pub running: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NoteFilter {
    pub kind: String,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SyncConfig {
    pub repo_url: String,
    pub branch: Option<String>,
}

/// 同步文件 frontmatter 对应的轻量结构
#[derive(Debug, Clone, Default)]
pub struct Frontmatter {
    pub id: String,
    pub title: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub archived: bool,
    pub deleted: bool,
    pub updated_at: String,
    pub device_id: String,
    pub body: String,
}

/// 应用内升级的检查结果
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub notes: String,
    pub asset: String,
    pub size: i64,
    pub has_update: bool,
}
