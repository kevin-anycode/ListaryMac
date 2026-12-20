//! Usage history: powers Listary's "smart ranking" (frequently / recently used items rank
//! higher), recent items and recent folders for Quick Switch.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::{EntryKind, now_secs};

pub const MAX_RECENT_ITEMS: usize = 40;
pub const MAX_FOLDER_HISTORY: usize = 40;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UsageStat {
    pub count: u32,
    pub last_used: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UsageData {
    pub stats: HashMap<String, UsageStat>,
    /// Most recently opened items first.
    pub recent_items: Vec<String>,
    /// Most recently visited folders first (Quick Switch history).
    pub folder_history: Vec<String>,
}

fn bump(list: &mut Vec<String>, value: &str, cap: usize) {
    if let Some(pos) = list.iter().position(|p| p == value) {
        list.remove(pos);
    }
    list.insert(0, value.to_string());
    list.truncate(cap);
}

impl UsageData {
    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Record that an item was opened (file, folder or app).
    pub fn record_open(&mut self, path: &str, kind: EntryKind) {
        let now = now_secs();
        let stat = self.stats.entry(path.to_string()).or_default();
        stat.count = stat.count.saturating_add(1);
        stat.last_used = now;
        bump(&mut self.recent_items, path, MAX_RECENT_ITEMS);
        if kind.is_dir_like() {
            bump(&mut self.folder_history, path, MAX_FOLDER_HISTORY);
        }
    }

    /// Record that a folder was entered (Quick Switch or "open containing folder").
    pub fn record_folder_visit(&mut self, path: &str) {
        let now = now_secs();
        let stat = self.stats.entry(path.to_string()).or_default();
        stat.count = stat.count.saturating_add(1);
        stat.last_used = now;
        bump(&mut self.folder_history, path, MAX_FOLDER_HISTORY);
    }

    pub fn clear_history(&mut self) {
        self.recent_items.clear();
        self.folder_history.clear();
    }

    /// Remove a path from recents/history (e.g. after moving it to the trash).
    pub fn forget_path(&mut self, path: &str) {
        self.recent_items.retain(|p| p != path);
        self.folder_history.retain(|p| p != path);
        self.stats.remove(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recents_are_deduped_and_ordered() {
        let mut u = UsageData::default();
        u.record_open("/a", EntryKind::File);
        u.record_open("/b", EntryKind::Dir);
        u.record_open("/a", EntryKind::File);
        assert_eq!(u.recent_items, vec!["/a", "/b"]);
        assert_eq!(u.folder_history, vec!["/b"]);
        assert_eq!(u.stats["/a"].count, 2);
        assert!(u.stats["/a"].last_used > 0);
    }
}
