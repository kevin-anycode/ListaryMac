//! Persistent configuration (`config.json`) and the built-in defaults that mirror Listary's
//! filters, commands, web searches and actions.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const CONFIG_VERSION: u32 = 1;
pub const APP_NAME: &str = "ListaryMac";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    pub fn label(self) -> &'static str {
        match self {
            Lang::Zh => "简体中文",
            Lang::En => "English",
        }
    }

    /// Pick the UI language from the macOS locale settings.
    pub fn detect_system() -> Self {
        let mut hints = String::new();
        if let Ok(out) = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output()
        {
            hints.push_str(&String::from_utf8_lossy(&out.stdout));
        }
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(key) {
                hints.push_str(&v);
            }
        }
        if hints.to_lowercase().contains("zh") {
            Lang::Zh
        } else {
            Lang::En
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneralConfig {
    pub language: Lang,
    /// Global hotkey that opens the launcher. Presets are listed in [`SEARCH_HOTKEY_PRESETS`].
    pub search_hotkey: String,
    /// Global hotkey that opens the folder picker for Quick Switch.
    pub quick_switch_hotkey: String,
    pub start_at_login: bool,
    pub max_results: usize,
    pub preview_default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexConfig {
    pub roots: Vec<String>,
    /// Directory names skipped anywhere in the tree.
    pub exclude_names: Vec<String>,
    /// Absolute path prefixes skipped while walking (supports `~`).
    pub exclude_paths: Vec<String>,
    pub index_hidden: bool,
    /// Watch roots with FSEvents and update the index in near real-time.
    pub watch: bool,
    /// 0 = only automatic watching (or never, if `watch` is false); otherwise periodic rescan
    /// interval in minutes.
    pub rescan_minutes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterTarget {
    Any,
    Folder,
    File,
    App,
    Extensions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterConfig {
    pub enabled: bool,
    pub keyword: String,
    pub name_en: String,
    pub name_zh: String,
    pub target: FilterTarget,
    pub extensions: Vec<String>,
    /// Folders to search in. Empty = everywhere.
    pub scope: Vec<String>,
    /// Extra search terms implicitly added when this filter is used.
    pub extra_query: String,
}

impl FilterConfig {
    pub fn display_name(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh if !self.name_zh.trim().is_empty() => &self.name_zh,
            _ if !self.name_en.trim().is_empty() => &self.name_en,
            Lang::Zh => &self.name_zh,
            Lang::En => &self.name_en,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchConfig {
    pub enabled: bool,
    pub keyword: String,
    pub title_en: String,
    pub title_zh: String,
    /// Must contain `{query}` unless it is a plain "open this site" shortcut (e.g. Gmail).
    pub url_template: String,
}

impl WebSearchConfig {
    pub fn title(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh if !self.title_zh.trim().is_empty() => &self.title_zh,
            _ if !self.title_en.trim().is_empty() => &self.title_en,
            Lang::Zh => &self.title_zh,
            Lang::En => &self.title_en,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandConfig {
    pub enabled: bool,
    pub keyword: String,
    pub title_en: String,
    pub title_zh: String,
    /// Executable path or name looked up in `PATH`.
    pub program: String,
    /// Argument template. Supports `{query}` and `{current_folder}`.
    pub args: String,
    /// Working directory template. Empty = current folder.
    pub workdir: String,
    pub silent: bool,
    pub admin: bool,
}

impl CommandConfig {
    pub fn title(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh if !self.title_zh.trim().is_empty() => &self.title_zh,
            _ if !self.title_en.trim().is_empty() => &self.title_en,
            Lang::Zh => &self.title_zh,
            Lang::En => &self.title_en,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionConfig {
    pub enabled: bool,
    pub keyword: String,
    pub title_en: String,
    pub title_zh: String,
    pub program: String,
    /// Argument template. Supports `{action_path}` and `{action_path:parent}`.
    pub args: String,
    pub workdir: String,
    pub silent: bool,
    pub admin: bool,
}

impl ActionConfig {
    pub fn title(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh if !self.title_zh.trim().is_empty() => &self.title_zh,
            _ if !self.title_en.trim().is_empty() => &self.title_en,
            Lang::Zh => &self.title_zh,
            Lang::En => &self.title_en,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FavoriteConfig {
    pub path: String,
    #[serde(default)]
    pub name: String,
}

impl FavoriteConfig {
    pub fn display_name(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.clone();
        }
        Path::new(&self.path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.path.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub version: u32,
    pub general: GeneralConfig,
    pub index: IndexConfig,
    pub filters: Vec<FilterConfig>,
    pub web_searches: Vec<WebSearchConfig>,
    pub commands: Vec<CommandConfig>,
    pub actions: Vec<ActionConfig>,
    pub favorites: Vec<FavoriteConfig>,
}

pub const SEARCH_HOTKEY_PRESETS: &[&str] = &[
    "Alt+Space",
    "Ctrl+Space",
    "Ctrl+Alt+Space",
    "Cmd+Shift+Space",
    "Alt+F",
    "F2",
];

pub const QUICK_SWITCH_HOTKEY_PRESETS: &[&str] = &[
    "Alt+G",
    "Ctrl+Alt+G",
    "Cmd+Shift+G",
    "Ctrl+G",
    "F3",
    "Alt+Q",
];

pub const DOC_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "rtf", "pages", "numbers",
    "key", "epub", "csv", "odt", "ods", "odp",
];
pub const PIC_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "tiff", "tif", "svg", "ico", "psd",
    "ai", "sketch", "raw", "cr2", "nef",
];
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "mov", "avi", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "ts", "3gp",
];
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "flac", "aac", "ogg", "m4a", "wma", "ape", "opus", "aiff", "mid", "midi",
];
pub const CODE_EXTENSIONS: &[&str] = &[
    "rs", "py", "js", "mjs", "cjs", "ts", "tsx", "jsx", "go", "java", "c", "cc", "cpp", "h", "hpp",
    "swift", "m", "mm", "rb", "php", "cs", "kt", "kts", "sh", "zsh", "bash", "fish", "json",
    "toml", "yaml", "yml", "xml", "html", "htm", "css", "scss", "less", "sql", "lua", "pl", "r",
    "vue", "svelte", "dart", "scala", "ex", "exs", "hs", "zig", "nim",
];
pub const ARCHIVE_EXTENSIONS: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "dmg", "iso", "pkg", "tgz",
];

/// Expand a leading `~` to the user's home directory.
pub fn expand_tilde(input: &str) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~"
        && let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf())
    {
        return home;
    }
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf())
    {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: Lang::detect_system(),
            search_hotkey: "Alt+Space".into(),
            quick_switch_hotkey: "Alt+G".into(),
            start_at_login: false,
            max_results: 300,
            preview_default: false,
        }
    }
}

impl Default for IndexConfig {
    fn default() -> Self {
        Self {
            roots: vec!["~".into(), "/Applications".into()],
            exclude_names: vec![
                ".git".into(),
                ".svn".into(),
                ".hg".into(),
                "node_modules".into(),
                "target".into(),
                ".Trash".into(),
                ".cache".into(),
                "__pycache__".into(),
                ".venv".into(),
                "venv".into(),
            ],
            exclude_paths: vec!["~/Library".into(), "~/.Trash".into()],
            index_hidden: false,
            watch: true,
            rescan_minutes: 0,
        }
    }
}

fn filter(
    keyword: &str,
    name_en: &str,
    name_zh: &str,
    target: FilterTarget,
    extensions: &[&str],
) -> FilterConfig {
    FilterConfig {
        enabled: true,
        keyword: keyword.into(),
        name_en: name_en.into(),
        name_zh: name_zh.into(),
        target,
        extensions: extensions.iter().map(|s| s.to_string()).collect(),
        scope: Vec::new(),
        extra_query: String::new(),
    }
}

pub fn default_filters() -> Vec<FilterConfig> {
    vec![
        filter("folder", "Folders", "文件夹", FilterTarget::Folder, &[]),
        filter("file", "Files", "文件", FilterTarget::File, &[]),
        filter(
            "doc",
            "Documents",
            "文档",
            FilterTarget::Extensions,
            DOC_EXTENSIONS,
        ),
        filter(
            "pic",
            "Pictures",
            "图片",
            FilterTarget::Extensions,
            PIC_EXTENSIONS,
        ),
        filter(
            "video",
            "Videos",
            "视频",
            FilterTarget::Extensions,
            VIDEO_EXTENSIONS,
        ),
        filter(
            "audio",
            "Music",
            "音频",
            FilterTarget::Extensions,
            AUDIO_EXTENSIONS,
        ),
        filter(
            "code",
            "Code",
            "代码",
            FilterTarget::Extensions,
            CODE_EXTENSIONS,
        ),
        filter(
            "archive",
            "Archives",
            "压缩包",
            FilterTarget::Extensions,
            ARCHIVE_EXTENSIONS,
        ),
        filter("app", "Applications", "应用", FilterTarget::App, &[]),
    ]
}

fn web(keyword: &str, title_en: &str, title_zh: &str, url: &str) -> WebSearchConfig {
    WebSearchConfig {
        enabled: true,
        keyword: keyword.into(),
        title_en: title_en.into(),
        title_zh: title_zh.into(),
        url_template: url.into(),
    }
}

pub fn default_web_searches() -> Vec<WebSearchConfig> {
    vec![
        web(
            "g",
            "Google",
            "Google",
            "https://www.google.com/search?q={query}",
        ),
        web(
            "wiki",
            "Wikipedia",
            "维基百科",
            "https://en.wikipedia.org/w/index.php?search={query}",
        ),
        web(
            "so",
            "Stack Overflow",
            "Stack Overflow",
            "https://stackoverflow.com/search?q={query}",
        ),
        web(
            "bing",
            "Bing",
            "必应",
            "https://www.bing.com/search?q={query}",
        ),
        web("b", "Baidu", "百度", "https://www.baidu.com/s?wd={query}"),
        web("gmail", "Gmail", "Gmail", "https://mail.google.com/"),
        web(
            "twitter",
            "Twitter / X",
            "Twitter / X",
            "https://x.com/search?q={query}",
        ),
        web(
            "youtube",
            "YouTube",
            "YouTube",
            "https://www.youtube.com/results?search_query={query}",
        ),
        web(
            "maps",
            "Google Maps",
            "谷歌地图",
            "https://www.google.com/maps/search/{query}",
        ),
        web(
            "amazon",
            "Amazon",
            "亚马逊",
            "https://www.amazon.com/s?k={query}",
        ),
        web(
            "ebay",
            "eBay",
            "eBay",
            "https://www.ebay.com/sch/i.html?_nkw={query}",
        ),
        web(
            "imdb",
            "IMDb",
            "IMDb",
            "https://www.imdb.com/find/?q={query}",
        ),
        web(
            "facebook",
            "Facebook",
            "Facebook",
            "https://www.facebook.com/search/top?q={query}",
        ),
        web(
            "github",
            "GitHub",
            "GitHub",
            "https://github.com/search?q={query}",
        ),
        web(
            "bilibili",
            "Bilibili",
            "哔哩哔哩",
            "https://search.bilibili.com/all?keyword={query}",
        ),
        web(
            "zhihu",
            "Zhihu",
            "知乎",
            "https://www.zhihu.com/search?type=content&q={query}",
        ),
    ]
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            general: GeneralConfig::default(),
            index: IndexConfig::default(),
            filters: default_filters(),
            web_searches: default_web_searches(),
            commands: Vec::new(),
            actions: Vec::new(),
            favorites: Vec::new(),
        }
    }
}

impl AppConfig {
    /// Directory where config, index and usage data live. Can be overridden with
    /// `LISTARY_DATA_DIR` (useful for portable setups and tests).
    pub fn data_dir() -> PathBuf {
        if let Ok(dir) = std::env::var("LISTARY_DATA_DIR")
            && !dir.trim().is_empty()
        {
            return PathBuf::from(dir);
        }
        let base = directories::BaseDirs::new()
            .map(|b| b.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        base.join(APP_NAME)
    }

    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.json")
    }

    pub fn index_path() -> PathBuf {
        Self::data_dir().join("index.bin")
    }

    pub fn usage_path() -> PathBuf {
        Self::data_dir().join("usage.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<AppConfig>(&text) {
                Ok(mut cfg) => {
                    cfg.sanitize();
                    cfg
                }
                Err(err) => {
                    eprintln!(
                        "[config] could not parse {}: {err}; using defaults",
                        path.display()
                    );
                    let _ = fs::copy(&path, path.with_extension("json.bak"));
                    AppConfig::default()
                }
            },
            Err(_) => AppConfig::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let dir = Self::data_dir();
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let path = Self::config_path();
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, json).with_context(|| format!("writing {}", tmp.display()))?;
        fs::rename(&tmp, &path).with_context(|| format!("replacing {}", path.display()))?;
        Ok(())
    }

    pub fn sanitize(&mut self) {
        self.general.max_results = self.general.max_results.clamp(50, 1000);
        for f in &mut self.filters {
            f.keyword = f.keyword.trim().to_lowercase();
            for e in &mut f.extensions {
                *e = e.trim().trim_start_matches('.').to_lowercase();
            }
            f.extensions.retain(|e| !e.is_empty());
        }
        for w in &mut self.web_searches {
            w.keyword = w.keyword.trim().to_lowercase();
        }
        for c in &mut self.commands {
            c.keyword = c.keyword.trim().to_lowercase();
        }
        for a in &mut self.actions {
            a.keyword = a.keyword.trim().to_lowercase();
        }
        self.favorites.retain(|f| !f.path.trim().is_empty());
    }

    pub fn filter_by_keyword(&self, keyword: &str) -> Option<&FilterConfig> {
        self.filters
            .iter()
            .find(|f| f.enabled && !f.keyword.is_empty() && f.keyword == keyword)
    }

    pub fn is_favorite(&self, path: &str) -> bool {
        self.favorites.iter().any(|f| f.path == path)
    }

    pub fn toggle_favorite(&mut self, path: &str) -> bool {
        if let Some(pos) = self.favorites.iter().position(|f| f.path == path) {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.push(FavoriteConfig {
                path: path.to_string(),
                name: String::new(),
            });
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrip() {
        let cfg = AppConfig::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.filters.len(), 9);
        assert_eq!(back.web_searches.len(), 16);
        assert!(back.filter_by_keyword("folder").is_some());
        assert!(back.filter_by_keyword("doc").is_some());
    }

    #[test]
    fn tilde_expansion() {
        let p = expand_tilde("~/Library");
        assert!(p.is_absolute());
        assert!(p.ends_with("Library"));
    }
}
