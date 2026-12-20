//! Core data types shared by the indexer, search engine and UI.

use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use pinyin::ToPinyin;
use serde::{Deserialize, Serialize};

/// What kind of filesystem object an index entry represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Dir,
    /// A macOS application bundle (`.app` directory treated as a single launchable item).
    App,
}

impl EntryKind {
    pub fn is_dir_like(self) -> bool {
        matches!(self, EntryKind::Dir | EntryKind::App)
    }

    /// Can files be pasted *into* this entry?
    pub fn accepts_drop(self) -> bool {
        matches!(self, EntryKind::Dir)
    }
}

/// One indexed filesystem item.
///
/// The struct is deliberately compact: only the path (twice, original + lower-case for fast
/// matching) and a handful of scalars are kept in memory. Serialized to `index.bin` with bincode.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileEntry {
    /// Absolute path as originally spelled on disk.
    pub path: Arc<str>,
    /// Full path lower-cased for case-insensitive matching. Byte offsets may differ from `path`
    /// for exotic Unicode, so the lower-case file-name offset is stored explicitly.
    pub path_lower: String,
    /// Byte offset of the file name inside `path`.
    pub name_start: u32,
    /// Byte offset of the lower-case file name inside `path_lower`.
    pub name_lower_start: u32,
    pub kind: EntryKind,
    /// Lower-case extension without the dot (empty for directories).
    pub ext: String,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub mtime: i64,
    /// Depth below the indexed root (1 = directly inside the root).
    pub depth: u16,
    /// Full pinyin for CJK file names, lower-case, no separators.
    pub pinyin: String,
    /// First letters of the pinyin syllables for CJK file names.
    pub pinyin_initials: String,
    /// Word-boundary acronym of the name ("Visual Note Demo" → "vnd") precomputed for fast
    /// acronym matching.
    #[serde(default)]
    pub acronym: String,
    /// Length in bytes of the lower-cased indexed root before this entry. Path search only looks
    /// at folders *below* the indexed root, so `/Users/<name>` doesn't match every result.
    #[serde(default)]
    pub root_start: u32,
}

impl FileEntry {
    /// Build an entry from a path. Returns `None` when the path has no file name.
    pub fn from_path(
        path: &Path,
        kind: EntryKind,
        size: u64,
        mtime: i64,
        depth: u16,
    ) -> Option<Self> {
        let path_str: Arc<str> = Arc::from(path.to_string_lossy().into_owned());
        Self::from_parts(path_str, kind, size, mtime, depth)
    }

    pub fn from_parts(
        path: Arc<str>,
        kind: EntryKind,
        size: u64,
        mtime: i64,
        depth: u16,
    ) -> Option<Self> {
        let trimmed = path.trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        let name_start = trimmed.rfind('/').map(|i| i + 1).unwrap_or(0);
        let name = &trimmed[name_start..];
        if name.is_empty() {
            return None;
        }

        let lower = path.to_lowercase();
        let lower_trimmed_len = lower.trim_end_matches('/').len();
        let dir_end_orig = name_start;
        let dir_prefix = &path[..dir_end_orig];
        let dir_lower = dir_prefix.to_lowercase();
        let name_lower_start = dir_lower.len().min(lower_trimmed_len);

        let ext = if kind == EntryKind::File {
            extension_of(name)
        } else {
            String::new()
        };

        let (pinyin, pinyin_initials) = if name.chars().any(|c| c as u32 >= 0x3400) {
            pinyin_of(name)
        } else {
            (String::new(), String::new())
        };

        let acronym = acronym_string(name);

        Some(Self {
            path,
            path_lower: lower,
            name_start: name_start as u32,
            name_lower_start: name_lower_start as u32,
            kind,
            ext,
            size,
            mtime,
            depth,
            pinyin,
            pinyin_initials,
            acronym,
            root_start: 0,
        })
    }

    /// Original display name (last path component).
    #[inline]
    pub fn name(&self) -> &str {
        &self.path[self.name_start as usize..]
    }

    /// Lower-case name used for matching.
    #[inline]
    pub fn name_lower(&self) -> &str {
        let start = (self.name_lower_start as usize).min(self.path_lower.len());
        self.path_lower[start..].trim_end_matches('/')
    }

    /// Parent directory (without trailing slash, "/" for root-level items).
    pub fn parent(&self) -> &str {
        let start = self.name_start as usize;
        if start == 0 {
            return "/";
        }
        let parent = self.path[..start].trim_end_matches('/');
        if parent.is_empty() { "/" } else { parent }
    }

    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }

    pub fn is_app(&self) -> bool {
        self.kind == EntryKind::App
    }

    pub fn is_file(&self) -> bool {
        self.kind == EntryKind::File
    }

    /// Depth used for ranking. Entries restored from the cache keep their stored value.
    #[inline]
    pub fn depth_f32(&self) -> f32 {
        self.depth as f32
    }
}

/// Extension of a file name, lower-cased, without a leading dot.
pub fn extension_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// Whether character index `i` starts a word: start of string, after a separator, camelCase
/// bump, letter/digit transition, or the last capital of an acronym before a lowercase word.
pub fn char_is_word_boundary(chars: &[char], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let prev = chars[i - 1];
    let cur = chars[i];
    if !cur.is_alphanumeric() {
        return false;
    }
    if !prev.is_alphanumeric() {
        return true;
    }
    if prev.is_lowercase() && cur.is_uppercase() {
        return true;
    }
    if prev.is_numeric() != cur.is_numeric() {
        return true;
    }
    if prev.is_uppercase()
        && cur.is_uppercase()
        && chars.get(i + 1).is_some_and(|c| c.is_lowercase())
    {
        return true;
    }
    false
}

/// Extract the word-boundary acronym of a name ("Visual Note Demo" → "vnd").
pub fn acronym_string(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_alphanumeric()
            && char_is_word_boundary(&chars, i)
            && let Some(lower) = c.to_lowercase().next()
        {
            out.push(lower);
        }
    }
    out
}

/// Acronym plus the character index of every initial, used for highlighting on a match.
pub fn acronym_info(name: &str) -> (String, Vec<usize>) {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    let mut pos = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_alphanumeric()
            && char_is_word_boundary(&chars, i)
            && let Some(lower) = c.to_lowercase().next()
        {
            out.push(lower);
            pos.push(i);
        }
    }
    (out, pos)
}

/// Full pinyin and pinyin initials for the CJK characters in `name`.
pub fn pinyin_of(name: &str) -> (String, String) {
    let mut full = String::new();
    let mut initials = String::new();
    for c in name.chars() {
        if let Some(p) = c.to_pinyin() {
            full.push_str(p.plain());
            initials.push_str(p.first_letter());
        }
    }
    (full, initials)
}

/// Human readable byte size, e.g. `1.4 MB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// Current Unix time in seconds.
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Convert filesystem modification time to Unix seconds.
pub fn system_time_to_secs(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// File category used for icons and the category label in the result list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Folder,
    App,
    Document,
    Image,
    Video,
    Audio,
    Code,
    Archive,
    Other,
}

impl Category {
    pub fn of_entry(entry: &FileEntry) -> Self {
        match entry.kind {
            EntryKind::Dir => Category::Folder,
            EntryKind::App => Category::App,
            EntryKind::File => Self::from_ext(&entry.ext),
        }
    }

    pub fn from_ext(ext: &str) -> Self {
        match ext {
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "rtf"
            | "pages" | "numbers" | "key" | "epub" | "csv" | "odt" | "ods" | "odp" => {
                Category::Document
            }
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "heif" | "tiff" | "tif"
            | "svg" | "ico" | "psd" | "ai" | "sketch" | "raw" | "cr2" | "nef" => Category::Image,
            "mp4" | "mkv" | "mov" | "avi" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "3gp" => Category::Video,
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "ape" | "opus" | "aiff"
            | "mid" | "midi" => Category::Audio,
            "rs" | "py" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "go" | "java" | "c"
            | "cc" | "cpp" | "h" | "hpp" | "swift" | "m" | "mm" | "rb" | "php" | "cs" | "kt"
            | "kts" | "sh" | "zsh" | "bash" | "fish" | "json" | "toml" | "yaml" | "yml" | "xml"
            | "html" | "htm" | "css" | "scss" | "less" | "sql" | "lua" | "pl" | "r" | "vue"
            | "svelte" | "dart" | "scala" | "ex" | "exs" | "hs" | "zig" | "nim" => Category::Code,
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "dmg" | "iso" | "pkg"
            | "tgz" => Category::Archive,
            _ => Category::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_parsing() {
        let entry = FileEntry::from_path(
            Path::new("/Users/me/Projects/Annual Report.PDF"),
            EntryKind::File,
            2048,
            100,
            3,
        )
        .unwrap();
        assert_eq!(entry.name(), "Annual Report.PDF");
        assert_eq!(entry.name_lower(), "annual report.pdf");
        assert_eq!(entry.parent(), "/Users/me/Projects");
        assert_eq!(entry.ext, "pdf");
        assert_eq!(human_size(2048), "2.00 KB");
    }

    #[test]
    fn pinyin_initials() {
        let entry =
            FileEntry::from_parts(Arc::from("/tmp/微信报告.docx"), EntryKind::File, 1, 0, 1)
                .unwrap();
        assert!(entry.pinyin.starts_with("weixin"));
        assert!(entry.pinyin_initials.starts_with("wx"));
        assert_eq!(entry.name(), "微信报告.docx");
    }

    #[test]
    fn category_mapping() {
        assert_eq!(Category::from_ext("rs"), Category::Code);
        assert_eq!(Category::from_ext("pdf"), Category::Document);
        assert_eq!(Category::from_ext("mp4"), Category::Video);
        assert_eq!(Category::from_ext("weirdext"), Category::Other);
    }
}
