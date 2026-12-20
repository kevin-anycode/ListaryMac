//! Filesystem index: fast parallel scan, persistent cache (bincode) and real-time updates via
//! FSEvents (`notify`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::config::{IndexConfig, expand_tilde};
use crate::model::{EntryKind, FileEntry, now_secs, system_time_to_secs};

pub const INDEX_VERSION: u32 = 3;

/// In-memory index with a path -> position lookup table for O(1) updates.
#[derive(Default)]
pub struct Index {
    pub entries: Vec<FileEntry>,
    pub by_path: HashMap<Arc<str>, usize>,
    pub last_updated: i64,
    pub roots: Vec<String>,
}

#[derive(Serialize)]
struct PersistedRef<'a> {
    version: u32,
    entries: &'a [FileEntry],
    last_updated: i64,
    roots: &'a [String],
}

#[derive(Deserialize)]
struct Persisted {
    version: u32,
    entries: Vec<FileEntry>,
    last_updated: i64,
    roots: Vec<String>,
}

impl Index {
    pub fn from_entries(entries: Vec<FileEntry>, roots: Vec<String>) -> Self {
        let mut by_path = HashMap::with_capacity(entries.len());
        for (i, e) in entries.iter().enumerate() {
            by_path.insert(e.path.clone(), i);
        }
        Self {
            entries,
            by_path,
            last_updated: now_secs(),
            roots,
        }
    }

    pub fn rebuild_lookup(&mut self) {
        self.by_path.clear();
        self.by_path.reserve(self.entries.len());
        for (i, e) in self.entries.iter().enumerate() {
            self.by_path.insert(e.path.clone(), i);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, path: &str) -> bool {
        self.by_path.contains_key(path)
    }

    /// Insert or update an entry. Returns true if it was newly added.
    pub fn upsert(&mut self, entry: FileEntry) -> bool {
        if let Some(&idx) = self.by_path.get(entry.path.as_ref()) {
            self.entries[idx] = entry;
            false
        } else {
            let idx = self.entries.len();
            self.by_path.insert(entry.path.clone(), idx);
            self.entries.push(entry);
            true
        }
    }

    /// Remove one path. Returns true when something was removed.
    pub fn remove(&mut self, path: &str) -> bool {
        let Some(idx) = self.by_path.remove(path) else {
            return false;
        };
        self.entries.swap_remove(idx);
        if idx < self.entries.len() {
            let moved = self.entries[idx].path.clone();
            self.by_path.insert(moved, idx);
        }
        true
    }

    /// Remove an entry and everything beneath it if it is a directory.
    pub fn remove_prefix(&mut self, prefix: &str) -> usize {
        let prefix = prefix.trim_end_matches('/');
        if prefix.is_empty() {
            return 0;
        }
        let keys: Vec<Arc<str>> = self
            .by_path
            .keys()
            .filter(|k| {
                let k = k.as_ref();
                k == prefix
                    || k.strip_prefix(prefix)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .cloned()
            .collect();
        let n = keys.len();
        for key in keys {
            self.remove(&key);
        }
        n
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let persisted = PersistedRef {
            version: INDEX_VERSION,
            entries: &self.entries,
            last_updated: self.last_updated,
            roots: &self.roots,
        };
        let bytes = bincode::serde::encode_to_vec(&persisted, bincode::config::standard())
            .context("encoding index")?;
        let tmp = path.with_extension("bin.tmp");
        fs::write(&tmp, &bytes).with_context(|| format!("writing {}", tmp.display()))?;
        fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
        Ok(())
    }

    pub fn load(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        let (p, _): (Persisted, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).ok()?;
        if p.version != INDEX_VERSION {
            return None;
        }
        let mut index = Self {
            entries: p.entries,
            by_path: HashMap::new(),
            last_updated: p.last_updated,
            roots: p.roots,
        };
        index.rebuild_lookup();
        Some(index)
    }
}

/// Index shared between UI thread, search worker, scanner and watcher.
pub struct SharedIndex {
    pub data: RwLock<Index>,
    pub generation: AtomicU64,
}

impl SharedIndex {
    pub fn new(index: Index) -> Arc<Self> {
        Arc::new(Self {
            data: RwLock::new(index),
            generation: AtomicU64::new(1),
        })
    }

    pub fn count(&self) -> usize {
        self.data.read().len()
    }

    pub fn bump_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }
}

#[derive(Clone, Debug)]
pub struct IndexSettings {
    pub roots: Vec<PathBuf>,
    pub exclude_names: HashSet<String>,
    pub exclude_paths: Vec<PathBuf>,
    pub index_hidden: bool,
    pub watch: bool,
    pub rescan_minutes: u32,
}

impl IndexSettings {
    pub fn from_config(cfg: &IndexConfig) -> Self {
        let mut roots: Vec<PathBuf> = cfg
            .roots
            .iter()
            .map(|r| normalize_path(&expand_tilde(r)))
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        // Remove duplicates and roots already covered by a parent root.
        roots.sort_by_key(|p| p.components().count());
        let mut kept: Vec<PathBuf> = Vec::new();
        for root in roots {
            if !kept.iter().any(|k| root == *k || root.starts_with(k)) {
                kept.push(root);
            }
        }
        if kept.is_empty()
            && let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf())
        {
            kept.push(home);
        }

        let exclude_names: HashSet<String> = cfg
            .exclude_names
            .iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let mut exclude_paths: Vec<PathBuf> = cfg
            .exclude_paths
            .iter()
            .map(|s| normalize_path(&expand_tilde(s)))
            .filter(|p| p.is_absolute())
            .collect();
        // Scanning the whole disk: keep macOS system internals out unless explicitly indexed.
        if kept.iter().any(|r| r == Path::new("/")) {
            for p in [
                "/System",
                "/private",
                "/dev",
                "/Volumes",
                "/Library",
                "/Network",
                "/cores",
                "/.Spotlight-V100",
                "/.fseventsd",
                "/.DocumentRevisions-V100",
            ] {
                let pb = PathBuf::from(p);
                if !exclude_paths.contains(&pb) && !kept.iter().any(|r| r.starts_with(&pb)) {
                    exclude_paths.push(pb);
                }
            }
        }

        Self {
            roots: kept,
            exclude_names,
            exclude_paths,
            index_hidden: cfg.index_hidden,
            watch: cfg.watch,
            rescan_minutes: cfg.rescan_minutes,
        }
    }

    pub fn root_strings(&self) -> Vec<String> {
        self.roots
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }
}

fn normalize_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    let trimmed = s.trim_end_matches('/');
    if trimmed.is_empty() && s.starts_with('/') {
        PathBuf::from("/")
    } else {
        PathBuf::from(trimmed)
    }
}

/// Events sent from background index workers to the UI.
#[derive(Clone, Debug)]
pub enum IndexEvent {
    ScanStarted {
        token: u64,
    },
    ScanProgress {
        token: u64,
        count: usize,
    },
    ScanFinished {
        token: u64,
        count: usize,
        elapsed_ms: u128,
        errors: usize,
    },
    Updated {
        count: usize,
        added: usize,
        removed: usize,
        updated: usize,
    },
    Error {
        message: String,
    },
}

/// Owns background workers and the channel that delivers [`IndexEvent`]s.
pub struct IndexHandle {
    pub shared: Arc<SharedIndex>,
    ui_rx: Receiver<IndexEvent>,
    ui_tx: Sender<IndexEvent>,
    token: Arc<AtomicU64>,
    stop_flags: Mutex<Vec<Arc<AtomicBool>>>,
    save_busy: Arc<AtomicBool>,
}

impl IndexHandle {
    pub fn new(initial: Index) -> Self {
        let (ui_tx, ui_rx) = mpsc::channel();
        Self {
            shared: SharedIndex::new(initial),
            ui_rx,
            ui_tx,
            token: Arc::new(AtomicU64::new(0)),
            stop_flags: Mutex::new(Vec::new()),
            save_busy: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn current_token(&self) -> u64 {
        self.token.load(Ordering::SeqCst)
    }

    pub fn events(&self) -> &Receiver<IndexEvent> {
        &self.ui_rx
    }

    fn stop_workers(&self) {
        let mut flags = self.stop_flags.lock();
        for f in flags.iter() {
            f.store(true, Ordering::SeqCst);
        }
        flags.clear();
    }

    /// Restart watcher/periodic workers and launch a fresh scan.
    pub fn configure(&self, settings: &IndexSettings) {
        self.stop_workers();
        self.refresh(settings);
        if settings.watch {
            self.spawn_watcher(settings.clone());
        }
        if settings.rescan_minutes > 0 {
            self.spawn_periodic(settings.clone());
        }
    }

    /// Launch a fresh full scan. Any older running scan is cancelled.
    pub fn refresh(&self, settings: &IndexSettings) {
        let token = self.token.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.ui_tx.send(IndexEvent::ScanStarted { token });
        spawn_scan(
            self.shared.clone(),
            self.token.clone(),
            token,
            settings.clone(),
            self.ui_tx.clone(),
        );
    }

    fn spawn_watcher(&self, settings: IndexSettings) {
        let stop = Arc::new(AtomicBool::new(false));
        self.stop_flags.lock().push(stop.clone());
        spawn_watcher(
            self.shared.clone(),
            settings,
            self.ui_tx.clone(),
            stop,
            self.token.clone(),
        );
    }

    fn spawn_periodic(&self, settings: IndexSettings) {
        let stop = Arc::new(AtomicBool::new(false));
        self.stop_flags.lock().push(stop.clone());
        let minutes = settings.rescan_minutes.max(1);
        let shared = self.shared.clone();
        let tx = self.ui_tx.clone();
        let token = self.token.clone();
        thread::Builder::new()
            .name("listary-periodic-scan".into())
            .spawn(move || {
                let interval = Duration::from_secs(minutes as u64 * 60);
                let mut waited = Duration::ZERO;
                while !stop.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(500));
                    waited += Duration::from_millis(500);
                    if waited >= interval {
                        waited = Duration::ZERO;
                        let t = token.fetch_add(1, Ordering::SeqCst) + 1;
                        let _ = tx.send(IndexEvent::ScanStarted { token: t });
                        spawn_scan(
                            shared.clone(),
                            token.clone(),
                            t,
                            settings.clone(),
                            tx.clone(),
                        );
                    }
                }
            })
            .ok();
    }

    /// Stop watcher/periodic workers (called on drop).
    pub fn shutdown(&self) {
        self.stop_workers();
    }

    /// Persist the index in the background (coalesces concurrent requests).
    pub fn request_save(&self, path: PathBuf) {
        if self.save_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let shared = self.shared.clone();
        let busy = self.save_busy.clone();
        let result = thread::Builder::new()
            .name("listary-index-save".into())
            .spawn(move || {
                let guard = shared.data.read();
                if let Err(err) = guard.save(&path) {
                    eprintln!("[index] save failed: {err:#}");
                }
                drop(guard);
                busy.store(false, Ordering::SeqCst);
            });
        if let Err(err) = result {
            eprintln!("[index] could not spawn save thread: {err}");
            self.save_busy.store(false, Ordering::SeqCst);
        }
    }
}

impl Drop for IndexHandle {
    fn drop(&mut self) {
        self.stop_workers();
    }
}

// ---------------------------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------------------------

fn name_lower(path: &Path) -> Option<String> {
    path.file_name().map(|n| n.to_string_lossy().to_lowercase())
}

/// The most specific indexed root that contains `path` (or `path` itself if none).
fn containing_root<'a>(path: &'a Path, roots: &'a [PathBuf]) -> &'a Path {
    roots
        .iter()
        .filter(|r| path == r.as_path() || path.starts_with(r))
        .max_by_key(|r| r.components().count())
        .map(|r| r.as_path())
        .unwrap_or(path)
}

/// Whether a child path should be skipped by the scanner/watcher for the given indexed root.
///
/// A configured excluded path is ignored when the indexed root is equal to or inside it, so a
/// user can explicitly index e.g. `~/Library/Mobile Documents` while `~/Library` stays excluded
/// for the home-folder root.
fn child_excluded(path: &Path, settings: &IndexSettings, root: &Path) -> bool {
    let Some(name) = name_lower(path) else {
        return true;
    };
    if !settings.index_hidden && name.starts_with('.') {
        return true;
    }
    if settings.exclude_names.contains(&name) {
        return true;
    }
    if settings
        .exclude_paths
        .iter()
        .any(|ex| !root.starts_with(ex) && (path == ex || path.starts_with(ex)))
    {
        return true;
    }
    false
}

fn is_app_bundle(path: &Path, is_dir: bool) -> bool {
    is_dir
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_lowercase().ends_with(".app"))
}

fn dir_entry_to_file_entry(
    path: &Path,
    is_dir: bool,
    size: u64,
    mtime: i64,
    depth: u16,
    root_start: u32,
) -> Option<FileEntry> {
    let kind = if is_dir {
        if is_app_bundle(path, true) {
            EntryKind::App
        } else {
            EntryKind::Dir
        }
    } else {
        EntryKind::File
    };
    let size = if kind == EntryKind::Dir { 0 } else { size };
    let mut entry = FileEntry::from_path(path, kind, size, mtime, depth)?;
    entry.root_start = root_start;
    Some(entry)
}

/// Byte length of a lower-cased root path without trailing slash ("/" → 0).
fn root_lower_len(root: &Path) -> u32 {
    root.to_string_lossy()
        .to_lowercase()
        .trim_end_matches('/')
        .len() as u32
}

/// Find the most specific indexed root containing `path` and return its lower-case byte length.
fn root_start_for(path: &Path, roots: &[PathBuf]) -> u32 {
    roots
        .iter()
        .filter(|r| path == r.as_path() || path.starts_with(r))
        .max_by_key(|r| r.components().count())
        .map(|r| root_lower_len(r))
        .unwrap_or(0)
}

fn meta_size_mtime(meta: Option<&fs::Metadata>) -> (u64, i64) {
    match meta {
        Some(m) => (
            if m.is_dir() { 0 } else { m.len() },
            m.modified().map(system_time_to_secs).unwrap_or(0),
        ),
        None => (0, 0),
    }
}

fn walk_meta_size_mtime(meta: Option<&walkdir::Metadata>) -> (u64, i64) {
    match meta {
        Some(m) => (
            if m.is_dir() { 0 } else { m.len() },
            m.modified().map(system_time_to_secs).unwrap_or(0),
        ),
        None => (0, 0),
    }
}

/// Scan a single top-level root. Returns collected entries.
fn scan_root(
    root: &Path,
    settings: &IndexSettings,
    counter: &AtomicUsize,
    tx: &Sender<IndexEvent>,
    token: u64,
    this_token: &AtomicU64,
) -> (Vec<FileEntry>, usize) {
    let mut out = Vec::new();
    let mut errors = 0usize;
    if !root.is_dir() {
        return (out, 1);
    }
    let root_trim = root_lower_len(root);
    let walker = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !child_excluded(e.path(), settings, root));
    let mut walker = walker;
    let mut local = 0usize;
    while let Some(item) = walker.next() {
        if this_token.load(Ordering::Relaxed) != token {
            return (Vec::new(), errors);
        }
        local += 1;
        if local.is_multiple_of(512) {
            let total = counter.fetch_add(512, Ordering::Relaxed) + 512;
            let _ = tx.send(IndexEvent::ScanProgress {
                token,
                count: total,
            });
        }
        let entry = match item {
            Ok(e) => e,
            Err(err) => {
                if err.depth() == 0 {
                    errors += 1;
                }
                continue;
            }
        };
        if entry.depth() == 0 {
            continue;
        }
        let ft = entry.file_type();
        if ft.is_symlink() {
            continue;
        }
        let is_dir = ft.is_dir();
        let path = entry.path();
        let (size, mtime) = walk_meta_size_mtime(entry.metadata().ok().as_ref());
        let depth = entry.depth().min(u16::MAX as usize) as u16;
        if let Some(fe) = dir_entry_to_file_entry(path, is_dir, size, mtime, depth, root_trim) {
            let is_app = fe.kind == EntryKind::App;
            out.push(fe);
            if is_app {
                walker.skip_current_dir();
            }
        }
    }
    (out, errors)
}

fn spawn_scan(
    shared: Arc<SharedIndex>,
    token: Arc<AtomicU64>,
    my_token: u64,
    settings: IndexSettings,
    tx: Sender<IndexEvent>,
) {
    let result = thread::Builder::new()
        .name("listary-scan".into())
        .spawn(move || {
            let started = Instant::now();
            let counter = AtomicUsize::new(0);
            let mut entries: Vec<FileEntry> = Vec::new();
            let mut errors = 0usize;
            let roots = settings.roots.clone();

            thread::scope(|scope| {
                let mut handles = Vec::new();
                for root in &roots {
                    let settings = &settings;
                    let counter = &counter;
                    let tx = &tx;
                    let token = &token;
                    handles
                        .push(scope.spawn(move || {
                            scan_root(root, settings, counter, tx, my_token, token)
                        }));
                }
                for h in handles {
                    match h.join() {
                        Ok((mut part, errs)) => {
                            entries.append(&mut part);
                            errors += errs;
                        }
                        Err(_) => errors += 1,
                    }
                }
            });

            if token.load(Ordering::SeqCst) != my_token {
                return;
            }

            // Deduplicate in case of overlapping/duplicate roots.
            let root_strings = settings.root_strings();
            let new_index = Index::from_entries(entries, root_strings);
            let count = new_index.len();
            {
                let mut guard = shared.data.write();
                *guard = new_index;
            }
            shared.bump_generation();
            let _ = tx.send(IndexEvent::ScanFinished {
                token: my_token,
                count,
                elapsed_ms: started.elapsed().as_millis(),
                errors,
            });
        });
    if let Err(err) = result {
        eprintln!("[index] failed to start scan thread: {err}");
    }
}

fn relative_depth(path: &Path, roots: &[PathBuf]) -> u16 {
    for root in roots {
        if let Ok(rel) = path.strip_prefix(root) {
            let n = rel.components().count();
            if n > 0 {
                return n.min(u16::MAX as usize) as u16;
            }
        }
    }
    path.components().count().min(60) as u16
}

/// Scan a directory subtree for watcher updates. When `include_root` is false only direct
/// children are returned (used for events that report a watched root itself).
fn scan_subtree(
    dir: &Path,
    settings: &IndexSettings,
    include_root: bool,
    stop: &AtomicBool,
) -> Vec<FileEntry> {
    let mut out = Vec::new();
    let base = relative_depth(dir, &settings.roots).max(1);
    let root_trim = root_start_for(dir, &settings.roots);
    let ctx_root = containing_root(dir, &settings.roots).to_path_buf();

    if !include_root {
        let Ok(rd) = fs::read_dir(dir) else {
            return out;
        };
        for child in rd.flatten() {
            if stop.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let path = child.path();
            if child_excluded(&path, settings, &ctx_root) {
                continue;
            }
            let Ok(ft) = child.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let is_dir = ft.is_dir();
            let (size, mtime) = meta_size_mtime(child.metadata().ok().as_ref());
            let depth = relative_depth(&path, &settings.roots).max(1);
            if let Some(fe) = dir_entry_to_file_entry(&path, is_dir, size, mtime, depth, root_trim)
            {
                out.push(fe);
            }
        }
        return out;
    }

    let mut walker = WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !child_excluded(e.path(), settings, &ctx_root));
    while let Some(item) = walker.next() {
        if stop.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let Ok(entry) = item else { continue };
        let wdepth = entry.depth();
        let ft = entry.file_type();
        if ft.is_symlink() {
            continue;
        }
        if wdepth == 0 && child_excluded(entry.path(), settings, &ctx_root) {
            continue;
        }
        let is_dir = ft.is_dir();
        let (size, mtime) = walk_meta_size_mtime(entry.metadata().ok().as_ref());
        let depth = base.saturating_add(wdepth.min(200) as u16);
        if let Some(fe) =
            dir_entry_to_file_entry(entry.path(), is_dir, size, mtime, depth, root_trim)
        {
            let is_app = fe.kind == EntryKind::App;
            out.push(fe);
            if is_app {
                walker.skip_current_dir();
            }
        }
    }
    out
}

fn spawn_watcher(
    shared: Arc<SharedIndex>,
    settings: IndexSettings,
    tx: Sender<IndexEvent>,
    stop: Arc<AtomicBool>,
    scan_token: Arc<AtomicU64>,
) {
    let result = thread::Builder::new()
        .name("listary-watcher".into())
        .spawn(move || {
            let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<Event>>();
            let mut watcher = match notify::recommended_watcher(move |res| {
                let _ = raw_tx.send(res);
            }) {
                Ok(w) => w,
                Err(err) => {
                    let _ = tx.send(IndexEvent::Error {
                        message: format!("Watcher init failed: {err}"),
                    });
                    return;
                }
            };
            for root in &settings.roots {
                if root.is_dir()
                    && let Err(err) = watcher.watch(root, RecursiveMode::Recursive)
                {
                    let _ = tx.send(IndexEvent::Error {
                        message: format!("Watching {} failed: {err}", root.display()),
                    });
                }
            }

            while !stop.load(Ordering::SeqCst) {
                // Wait for the first relevant event.
                let mut pending: HashSet<PathBuf> = HashSet::new();
                loop {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    match raw_rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(Ok(ev)) => {
                            if !matches!(ev.kind, EventKind::Access(_)) {
                                pending.extend(ev.paths);
                                break;
                            }
                        }
                        Ok(Err(_)) => {}
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }

                // Debounce: keep draining until 350 ms of quiet.
                loop {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    match raw_rx.recv_timeout(Duration::from_millis(350)) {
                        Ok(Ok(ev)) => {
                            if !matches!(ev.kind, EventKind::Access(_)) {
                                pending.extend(ev.paths);
                            }
                        }
                        Ok(Err(_)) => {}
                        Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => {
                            break;
                        }
                    }
                }
                if pending.is_empty() {
                    continue;
                }
                if stop.load(Ordering::SeqCst) {
                    return;
                }

                // Process ancestors before descendants.
                let mut paths: Vec<PathBuf> = pending.into_iter().collect();
                paths.sort_by_key(|p| p.components().count());

                let mut added = 0usize;
                let mut removed = 0usize;
                let mut updated = 0usize;
                let mut processed_dirs: Vec<PathBuf> = Vec::new();
                let mut snapshot: Vec<FileEntry> = Vec::new();
                let mut removals: Vec<String> = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();

                for path in paths {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    if path.as_os_str().is_empty() {
                        continue;
                    }
                    let is_root = settings.roots.iter().any(|r| r == &path);
                    let ctx_root = containing_root(&path, &settings.roots).to_path_buf();
                    if !is_root && child_excluded(&path, &settings, &ctx_root) {
                        continue;
                    }
                    // Skip if a directory ancestor was already rescanned in this batch.
                    if processed_dirs
                        .iter()
                        .any(|d| path != *d && path.starts_with(d))
                    {
                        continue;
                    }

                    let path_str = path.to_string_lossy().into_owned();
                    if path.exists() {
                        let meta = fs::symlink_metadata(&path).ok();
                        match meta {
                            Some(m) if m.file_type().is_symlink() => continue,
                            Some(m) if m.is_dir() => {
                                let include_root = !is_root;
                                if include_root {
                                    processed_dirs.push(path.clone());
                                }
                                // Remove the old subtree (or direct children) and re-add.
                                if include_root {
                                    removals.push(path_str.clone());
                                } else {
                                    // Only replace direct children of a watched root; collect
                                    // existing direct children to remove them individually.
                                    let prefix = format!("{}/", path_str.trim_end_matches('/'));
                                    let guard = shared.data.read();
                                    for key in guard.by_path.keys() {
                                        let k = key.as_ref();
                                        if let Some(rest) = k.strip_prefix(&prefix)
                                            && !rest.contains('/')
                                        {
                                            removals.push(k.to_string());
                                        }
                                    }
                                }
                                let fresh = scan_subtree(&path, &settings, include_root, &stop);
                                for fe in fresh {
                                    if seen.insert(fe.path.to_string()) {
                                        snapshot.push(fe);
                                    }
                                }
                            }
                            Some(_) => {
                                let (size, mtime) = meta_size_mtime(meta.as_ref());
                                let depth = relative_depth(&path, &settings.roots).max(1);
                                let kind_dir = false;
                                let root_trim = root_start_for(&path, &settings.roots);
                                // Drop any stale descendants in case a folder was replaced by a file.
                                removals.push(path_str.clone());
                                if let Some(fe) = dir_entry_to_file_entry(
                                    &path, kind_dir, size, mtime, depth, root_trim,
                                ) && seen.insert(fe.path.to_string())
                                {
                                    snapshot.push(fe);
                                }
                            }
                            None => removals.push(path_str),
                        }
                    } else {
                        removals.push(path_str);
                    }
                }

                if !snapshot.is_empty() || !removals.is_empty() {
                    let mut guard = shared.data.write();
                    for p in &removals {
                        removed += guard.remove_prefix(p);
                    }
                    for fe in snapshot {
                        if guard.upsert(fe) {
                            added += 1;
                        } else {
                            updated += 1;
                        }
                    }
                    guard.last_updated = now_secs();
                    drop(guard);
                }

                if snapshot_count_changed(added, removed, updated) {
                    shared.bump_generation();
                }
                let _ = scan_token.load(Ordering::Relaxed); // keep capture intentional
                let _ = tx.send(IndexEvent::Updated {
                    count: shared.count(),
                    added,
                    removed,
                    updated,
                });
            }
        });
    if let Err(err) = result {
        eprintln!("[index] failed to start watcher thread: {err}");
    }
}

fn snapshot_count_changed(added: usize, removed: usize, updated: usize) -> bool {
    added + removed + updated > 0
}

/// Build an empty index (used when no cache exists).
pub fn empty_index() -> Index {
    Index::default()
}

/// Load the cached index from disk, if present and valid.
pub fn load_cached(path: &Path) -> Option<Index> {
    Index::load(path)
}

/// Convenience helper used by `IndexConfig::default`-based scans.
pub fn settings_from_config(cfg: &IndexConfig) -> IndexSettings {
    IndexSettings::from_config(cfg)
}

/// Snapshot timing helper for tests / UI.
pub fn file_mtime(path: &Path) -> Option<i64> {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(|t| {
            t.duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "listary-mac-test-{name}-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn settings_for(root: &Path) -> IndexSettings {
        IndexSettings {
            roots: vec![root.to_path_buf()],
            exclude_names: ["node_modules".to_string(), ".git".to_string()]
                .into_iter()
                .collect(),
            exclude_paths: vec![],
            index_hidden: false,
            watch: false,
            rescan_minutes: 0,
        }
    }

    fn scan_sync(settings: &IndexSettings) -> Vec<FileEntry> {
        let (tx, rx) = mpsc::channel();
        let counter = AtomicUsize::new(0);
        let token = AtomicU64::new(1);
        let mut all = Vec::new();
        for root in &settings.roots {
            let (mut part, _) = scan_root(root, settings, &counter, &tx, 1, &token);
            all.append(&mut part);
        }
        drop(tx);
        while rx.try_recv().is_ok() {}
        all
    }

    #[test]
    fn scan_respects_excludes_hidden_and_bundles() {
        let root = temp_dir("scan");
        fs::create_dir_all(root.join("Projects/alpha")).unwrap();
        fs::create_dir_all(root.join("Projects/node_modules/pkg")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::create_dir_all(root.join("Applications/Demo.app/Contents")).unwrap();
        fs::write(root.join("Projects/alpha/readme.md"), "hello").unwrap();
        fs::write(root.join("Projects/node_modules/pkg/index.js"), "x").unwrap();
        fs::write(root.join(".hidden/secret.txt"), "x").unwrap();
        fs::write(root.join("Applications/Demo.app/Contents/Info.plist"), "x").unwrap();
        fs::write(root.join("notes.txt"), "hello").unwrap();

        let settings = settings_for(&root);
        let entries = scan_sync(&settings);
        let paths: Vec<String> = entries.iter().map(|e| e.path.to_string()).collect();
        assert!(paths.iter().any(|p| p.ends_with("notes.txt")));
        assert!(paths.iter().any(|p| p.ends_with("readme.md")));
        assert!(paths.iter().any(|p| p.ends_with("Demo.app")));
        assert!(!paths.iter().any(|p| p.contains("node_modules")));
        assert!(!paths.iter().any(|p| p.contains(".hidden")));
        assert!(!paths.iter().any(|p| p.contains("Contents/Info.plist")));

        let app = entries
            .iter()
            .find(|e| e.path.ends_with("Demo.app"))
            .unwrap();
        assert_eq!(app.kind, EntryKind::App);
        assert_eq!(app.depth, 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn index_upsert_remove_and_persistence() {
        let mut idx = Index::default();
        let e1 = FileEntry::from_path(Path::new("/a/b.txt"), EntryKind::File, 1, 0, 1).unwrap();
        let e2 = FileEntry::from_path(Path::new("/a/c/d.txt"), EntryKind::File, 1, 0, 2).unwrap();
        assert!(idx.upsert(e1.clone()));
        assert!(idx.upsert(e2));
        assert!(!idx.upsert(e1));
        assert_eq!(idx.len(), 2);
        assert_eq!(idx.remove_prefix("/a/c"), 1);
        assert_eq!(idx.len(), 1);
        assert!(idx.remove("/a/b.txt"));
        assert!(idx.is_empty());

        let dir = temp_dir("persist");
        let mut idx = Index::from_entries(
            vec![FileEntry::from_path(Path::new("/x/y.md"), EntryKind::File, 5, 9, 1).unwrap()],
            vec!["/x".into()],
        );
        idx.last_updated = 123;
        let path = dir.join("index.bin");
        idx.save(&path).unwrap();
        let loaded = Index::load(&path).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded.last_updated, 123);
        assert_eq!(loaded.entries[0].name(), "y.md");
        assert!(loaded.contains("/x/y.md"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn root_inside_excluded_prefix_is_still_indexed() {
        let base = temp_dir("nested-exclude");
        let root = base.join("Library/Mobile Documents");
        fs::create_dir_all(root.join("Notes")).unwrap();
        fs::write(root.join("Notes/plan.txt"), "hello").unwrap();
        let mut settings = settings_for(&root);
        settings.exclude_paths = vec![base.join("Library")];
        let entries = scan_sync(&settings);
        let paths: Vec<String> = entries.iter().map(|e| e.path.to_string()).collect();
        assert!(
            paths.iter().any(|p| p.ends_with("Notes/plan.txt")),
            "explicitly indexed root inside an excluded prefix must still be scanned: {paths:?}"
        );

        // With the parent as the root, the exclusion still applies to the nested library.
        let parent = settings_for(&base);
        let mut parent = parent;
        parent.exclude_paths = vec![base.join("Library")];
        let entries = scan_sync(&parent);
        assert!(entries.iter().all(|e| !e.path.contains("/Library/")));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn watcher_adds_and_removes_files_in_real_time() {
        let root = temp_dir("watch");
        fs::write(root.join("initial.txt"), "a").unwrap();
        let settings = IndexSettings {
            watch: true,
            rescan_minutes: 0,
            ..settings_for(&root)
        };
        let handle = IndexHandle::new(Index::default());
        handle.configure(&settings);

        // Wait for the initial scan to finish.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut scanned = false;
        while Instant::now() < deadline {
            if let Ok(IndexEvent::ScanFinished { token, .. }) =
                handle.events().recv_timeout(Duration::from_millis(100))
                && token == handle.current_token()
            {
                scanned = true;
                break;
            }
        }
        assert!(scanned, "initial scan did not finish");
        assert!(
            handle
                .shared
                .data
                .read()
                .contains(&root.join("initial.txt").to_string_lossy())
        );

        // Give FSEvents a moment to install the stream, then create a file.
        thread::sleep(Duration::from_millis(700));
        let fresh = root.join("fresh-file.txt");
        fs::write(&fresh, "hello watcher").unwrap();
        let fresh_s = fresh.to_string_lossy().into_owned();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut found = false;
        while Instant::now() < deadline {
            if handle.shared.data.read().contains(&fresh_s) {
                found = true;
                break;
            }
            // Drain the UI queue so the channel does not fill up.
            while handle.events().try_recv().is_ok() {}
            thread::sleep(Duration::from_millis(100));
        }
        assert!(found, "newly created file was not picked up by the watcher");

        // And removal.
        fs::remove_file(&fresh).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut removed = false;
        while Instant::now() < deadline {
            if !handle.shared.data.read().contains(&fresh_s) {
                removed = true;
                break;
            }
            while handle.events().try_recv().is_ok() {}
            thread::sleep(Duration::from_millis(100));
        }
        assert!(removed, "deleted file was not removed by the watcher");

        handle.shutdown();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn subtree_scan_finds_new_files() {
        let root = temp_dir("subtree");
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        let settings = settings_for(&root);
        let entries = scan_subtree(&root.join("sub"), &settings, true, &AtomicBool::new(false));
        let paths: Vec<String> = entries.iter().map(|e| e.path.to_string()).collect();
        assert!(paths.iter().any(|p| p.ends_with("sub")));
        assert!(paths.iter().any(|p| p.ends_with("deep")));
        assert_eq!(
            entries
                .iter()
                .find(|e| e.path.ends_with("sub"))
                .unwrap()
                .depth,
            1
        );
        let direct = scan_subtree(&root, &settings, false, &AtomicBool::new(false));
        assert!(direct.iter().all(|e| e.path.ends_with("sub")));
        let _ = fs::remove_dir_all(&root);
    }
}
