//! Application state, background event plumbing and the launcher UI.

mod launcher_ui;
mod settings_ui;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, TimeZone};
use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, FontId, Id, Key, Label, Layout, Margin,
    Modifiers, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, TextureHandle,
    TextureOptions, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2,
};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{TrayIcon, TrayIconBuilder};

use crate::actions::{self, FileClipboard};
use crate::config::{
    APP_VERSION, AppConfig, CommandConfig, Lang, QUICK_SWITCH_HOTKEY_PRESETS, SEARCH_HOTKEY_PRESETS,
};
use crate::i18n::{pretty_hotkey, tr};
use crate::index::{self, IndexEvent, IndexHandle, IndexSettings};
use crate::macos::{self, FrontApp};
use crate::model::{Category, EntryKind, FileEntry, human_size, now_secs, system_time_to_secs};
use crate::query::{
    BuiltinCommand, CommandPlan, CommandSource, QueryPlan, WebPlan, analyze_query,
    toggle_filter_token,
};
use crate::search::{SearchContext, SearchHit, search_entries};
use crate::theme;
use crate::usage::UsageData;

// ---------------------------------------------------------------------------------------------
// Small state types
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Launcher,
    QuickSwitch,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsTab {
    General,
    Filters,
    Commands,
    Web,
    Actions,
    Index,
    Favorites,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 8] = [
        SettingsTab::General,
        SettingsTab::Filters,
        SettingsTab::Commands,
        SettingsTab::Web,
        SettingsTab::Actions,
        SettingsTab::Index,
        SettingsTab::Favorites,
        SettingsTab::About,
    ];

    pub fn title(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (SettingsTab::General, Lang::En) => "General",
            (SettingsTab::General, Lang::Zh) => "通用",
            (SettingsTab::Filters, Lang::En) => "Filters",
            (SettingsTab::Filters, Lang::Zh) => "过滤器",
            (SettingsTab::Commands, Lang::En) => "Commands",
            (SettingsTab::Commands, Lang::Zh) => "命令",
            (SettingsTab::Web, Lang::En) => "Web Search",
            (SettingsTab::Web, Lang::Zh) => "网络搜索",
            (SettingsTab::Actions, Lang::En) => "Actions",
            (SettingsTab::Actions, Lang::Zh) => "动作",
            (SettingsTab::Index, Lang::En) => "Index",
            (SettingsTab::Index, Lang::Zh) => "索引",
            (SettingsTab::Favorites, Lang::En) => "Favorites",
            (SettingsTab::Favorites, Lang::Zh) => "收藏与菜单",
            (SettingsTab::About, Lang::En) => "About",
            (SettingsTab::About, Lang::Zh) => "关于",
        }
    }

    pub fn subtitle(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (SettingsTab::General, Lang::En) => "Hotkeys, language and startup behaviour",
            (SettingsTab::General, Lang::Zh) => "热键、语言与启动选项",
            (SettingsTab::Filters, Lang::En) => {
                "Narrow searches by type, folder or extra keywords (doc:, folder: …)"
            }
            (SettingsTab::Filters, Lang::Zh) => {
                "按类型、文件夹或附加关键词筛选结果（doc:、folder: …）"
            }
            (SettingsTab::Commands, Lang::En) => {
                "Run shell commands or apps from the search bar (opt, mkdir …)"
            }
            (SettingsTab::Commands, Lang::Zh) => "在搜索栏中运行命令或应用（opt、mkdir …）",
            (SettingsTab::Web, Lang::En) => "Search the web with keyword shortcuts (g, wiki, b …)",
            (SettingsTab::Web, Lang::Zh) => "使用关键词快捷搜索网页（g、wiki、b …）",
            (SettingsTab::Actions, Lang::En) => "Extra actions for search results (Ctrl+O menu)",
            (SettingsTab::Actions, Lang::Zh) => "搜索结果的自定义动作（Ctrl+O 菜单）",
            (SettingsTab::Index, Lang::En) => {
                "Choose what gets indexed and how updates are detected"
            }
            (SettingsTab::Index, Lang::Zh) => "设置索引范围与更新方式",
            (SettingsTab::Favorites, Lang::En) => {
                "Folders pinned to Quick Access and the menu-bar menu"
            }
            (SettingsTab::Favorites, Lang::Zh) => "固定在快速访问与菜单栏菜单中的文件夹",
            (SettingsTab::About, Lang::En) => "Version, shortcuts and query syntax",
            (SettingsTab::About, Lang::Zh) => "版本、快捷键与搜索语法",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QuickSection {
    Favorites,
    Recent,
    RecentFolders,
}

#[derive(Clone, Debug)]
pub struct QuickItem {
    pub path: String,
    pub name: String,
    pub subtitle: String,
    pub kind: EntryKind,
    pub category: Category,
    pub section: QuickSection,
}

#[derive(Clone, Debug)]
pub enum ActionCommand {
    Open,
    OpenContainingFolder,
    CopyPath,
    CopyFile,
    CutFile,
    Paste,
    Trash,
    ToggleFavorite,
    OpenInTerminal,
    Custom(usize),
}

#[derive(Clone, Debug)]
pub struct ActionEntry {
    pub cmd: ActionCommand,
    pub title: String,
    pub hint: String,
    pub danger: bool,
    pub separator_before: bool,
}

#[derive(Clone, Debug)]
pub struct ActionMenuState {
    pub entry: FileEntry,
    pub actions: Vec<ActionEntry>,
    pub selected: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub kind: ToastKind,
    pub message: String,
    pub until: Instant,
}

struct SearchRequest {
    seq: u64,
    fq: crate::query::FileQuery,
    usage: HashMap<String, crate::usage::UsageStat>,
    favorites: HashSet<String>,
    limit: usize,
    now: i64,
}

struct SearchResponse {
    seq: u64,
    hits: Vec<SearchHit>,
    elapsed_ms: f32,
}

/// OS events forwarded by the tray/hotkey handlers so they can also wake a hidden window.
enum AppEvent {
    Hotkey { id: u32, pressed: bool },
    Menu(String),
}

/// Headless-ish UI verification harness: `LISTARY_DEMO=query:report LISTARY_SCREENSHOT=/tmp/a.png`
/// drives the real application into a state, captures its framebuffer via egui and exits.
struct DebugHarness {
    scenario: String,
    shot_path: PathBuf,
    frames: usize,
    requested: bool,
    done: Arc<AtomicBool>,
    action_opened: bool,
    action_frame: usize,
    hide_frame: usize,
    started: Instant,
}

impl DebugHarness {
    fn from_env() -> Option<Self> {
        let scenario = std::env::var("LISTARY_DEMO").ok()?;
        let shot_path = PathBuf::from(
            std::env::var("LISTARY_SCREENSHOT").unwrap_or_else(|_| "/tmp/listary-shot.png".into()),
        );
        if let Some(parent) = shot_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Some(Self {
            scenario,
            shot_path,
            frames: 0,
            requested: false,
            done: Arc::new(AtomicBool::new(false)),
            action_opened: false,
            action_frame: 0,
            hide_frame: 0,
            started: Instant::now(),
        })
    }
}

// ---------------------------------------------------------------------------------------------
// The eframe application
// ---------------------------------------------------------------------------------------------

pub struct ListaryApp {
    // Configuration & data
    pub(crate) config: AppConfig,
    pub(crate) settings: AppConfig,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) settings_selected: usize,
    pub(crate) settings_error: Option<String>,
    pub(crate) settings_ext_buf: String,
    pub(crate) settings_scope_buf: String,
    pub(crate) settings_excl_names_buf: String,
    pub(crate) settings_excl_paths_buf: String,
    pub(crate) settings_buf_key: Option<(SettingsTab, usize)>,
    pub(crate) settings_saved_flash: Option<Instant>,
    pub(crate) usage: UsageData,
    home: PathBuf,

    // OS events from tray / global hotkey handlers
    app_events: Receiver<AppEvent>,

    // Index & search workers
    index: IndexHandle,
    search_tx: Sender<SearchRequest>,
    search_rx: Receiver<SearchResponse>,
    search_seq: u64,
    awaiting_seq: Option<u64>,
    searching: bool,
    last_search_ms: Option<f32>,
    scanning: bool,
    scan_count: usize,
    last_scan_ms: Option<u128>,
    last_scan_errors: usize,
    index_dirty: bool,
    last_index_save: Instant,
    search_dirty: bool,

    // Window / modes
    mode: Mode,
    shown: bool,
    focus_search: bool,
    quitting: bool,
    last_external_app: Option<FrontApp>,

    // Tray & hotkeys
    hotkey_manager: Option<GlobalHotKeyManager>,
    search_hotkey_id: Option<u32>,
    quick_hotkey_id: Option<u32>,
    pub(crate) hotkey_error: Option<String>,
    tray: Option<TrayIcon>,
    tray_menu: Option<Menu>,

    // Launcher state
    pub(crate) query: String,
    plan: QueryPlan,
    results: Vec<SearchHit>,
    quick_items: Vec<QuickItem>,
    selected: usize,
    scroll_to_selected: bool,
    action_menu: Option<ActionMenuState>,
    file_clipboard: FileClipboard,
    preview_open: bool,
    preview_key: String,
    preview_tex: Option<TextureHandle>,
    preview_tex_size: Vec2,
    preview_text: Option<String>,
    preview_failed: bool,
    preview_dir_count: Option<usize>,

    // Status
    toast: Option<Toast>,
    debug: Option<DebugHarness>,
}

impl ListaryApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::setup(&ctx);

        let config = AppConfig::load();
        let usage = UsageData::load(&AppConfig::usage_path());
        let home = directories::BaseDirs::new()
            .map(|b| b.home_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("/"));
        let cached =
            index::load_cached(&AppConfig::index_path()).unwrap_or_else(index::empty_index);
        let index = IndexHandle::new(cached);
        let lang = config.general.language;

        // Search worker: scan the index on a background thread so typing never blocks.
        let (search_tx, search_req_rx) = mpsc::channel::<SearchRequest>();
        let (search_resp_tx, search_rx) = mpsc::channel::<SearchResponse>();
        let shared = index.shared.clone();
        let worker_ctx = ctx.clone();
        thread::Builder::new()
            .name("listary-search".into())
            .spawn(move || {
                while let Ok(mut req) = search_req_rx.recv() {
                    // Coalesce queued requests: only the newest keystroke matters.
                    while let Ok(newer) = search_req_rx.try_recv() {
                        req = newer;
                    }
                    let started = Instant::now();
                    let hits = {
                        let guard = shared.data.read();
                        let favs = req.favorites;
                        let ctx_ref = SearchContext {
                            usage: &req.usage,
                            favorites: &favs,
                            now: req.now,
                        };
                        search_entries(&guard.entries, &req.fq, &ctx_ref, req.limit)
                    };
                    let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
                    if search_resp_tx
                        .send(SearchResponse {
                            seq: req.seq,
                            hits,
                            elapsed_ms,
                        })
                        .is_err()
                    {
                        break;
                    }
                    worker_ctx.request_repaint();
                }
            })
            .expect("spawn search worker");

        // Tray and hotkey handlers forward events into our own channel and wake the eframe logic
        // pass even while the window is hidden. (Setting a handler bypasses the crates' built-in
        // receivers, so we must not poll those receivers directly.)
        let (app_tx, app_rx) = mpsc::channel::<AppEvent>();
        let menu_tx = app_tx.clone();
        let wake = ctx.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
            let _ = menu_tx.send(AppEvent::Menu(event.id().as_ref().to_string()));
            wake.request_repaint();
        })));
        let hotkey_tx = app_tx.clone();
        let wake = ctx.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            let _ = hotkey_tx.send(AppEvent::Hotkey {
                id: event.id(),
                pressed: event.state() == HotKeyState::Pressed,
            });
            wake.request_repaint();
        }));

        let mut app = Self {
            app_events: app_rx,
            settings: config.clone(),
            settings_tab: SettingsTab::General,
            settings_selected: 0,
            settings_error: None,
            settings_ext_buf: String::new(),
            settings_scope_buf: String::new(),
            settings_excl_names_buf: String::new(),
            settings_excl_paths_buf: String::new(),
            settings_buf_key: None,
            settings_saved_flash: None,
            config,
            usage,
            home,
            index,
            search_tx,
            search_rx,
            search_seq: 0,
            awaiting_seq: None,
            searching: false,
            last_search_ms: None,
            scanning: false,
            scan_count: 0,
            last_scan_ms: None,
            last_scan_errors: 0,
            index_dirty: false,
            last_index_save: Instant::now(),
            search_dirty: false,
            mode: Mode::Launcher,
            shown: true,
            focus_search: true,
            quitting: false,
            last_external_app: None,
            hotkey_manager: None,
            search_hotkey_id: None,
            quick_hotkey_id: None,
            hotkey_error: None,
            tray: None,
            tray_menu: None,
            query: String::new(),
            plan: QueryPlan::Idle,
            results: Vec::new(),
            quick_items: Vec::new(),
            selected: 0,
            scroll_to_selected: false,
            action_menu: None,
            file_clipboard: FileClipboard::default(),
            preview_open: false,
            preview_key: String::new(),
            preview_tex: None,
            preview_tex_size: Vec2::ZERO,
            preview_text: None,
            preview_failed: false,
            preview_dir_count: None,
            toast: None,
            debug: DebugHarness::from_env(),
        };

        // Verification/screenshot runs skip global hotkey registration so repeated harness
        // invocations can never conflict with each other or with a running ListaryMac instance.
        if app.debug.is_none()
            && let Err(err) = app.register_hotkeys()
        {
            app.hotkey_error = Some(err.clone());
            app.set_toast(ToastKind::Error, err);
        }
        app.rebuild_tray(&ctx);
        app.preview_open = app.config.general.preview_default;
        app.refresh_quick_items();
        app.apply_debug_scenario();
        app.run_search(&ctx);

        // Start watcher + initial scan (cached entries are searchable immediately).
        let settings = IndexSettings::from_config(&app.config.index);
        app.scanning = true;
        app.index.configure(&settings);
        app.resize_and_position(&ctx);
        ctx.request_repaint();
        let _ = lang;
        app
    }

    // -----------------------------------------------------------------------------------------
    // Window management & event loop
    // -----------------------------------------------------------------------------------------

    fn window_metrics(&self) -> (f32, f32, bool) {
        match self.mode {
            Mode::Settings => (1080.0, 740.0, false),
            Mode::QuickSwitch => (820.0, 540.0, true),
            Mode::Launcher => {
                if self.preview_open {
                    (1200.0, 610.0, true)
                } else {
                    (860.0, 580.0, true)
                }
            }
        }
    }

    fn resize_and_position(&self, ctx: &egui::Context) {
        let (w, h, top_anchor) = self.window_metrics();
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w, h)));
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        if let Some(mon) = monitor {
            let x = ((mon.x - w) * 0.5).max(0.0);
            let y = if top_anchor {
                (mon.y * 0.16).max(0.0)
            } else {
                ((mon.y - h) * 0.5).max(0.0)
            };
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(x, y)));
        }
    }

    fn show_launcher(&mut self, ctx: &egui::Context, quick_switch: bool) {
        // Capture the app that owns the current dialog *before* we take focus.
        if let Some(app) = macos::frontmost_app()
            && app.pid != std::process::id() as i32
        {
            self.last_external_app = Some(app);
        }
        if self.mode == Mode::Settings && self.shown && self.settings != self.config {
            self.apply_settings_from_ui(ctx, false);
        }

        self.mode = if quick_switch {
            Mode::QuickSwitch
        } else {
            Mode::Launcher
        };
        self.query.clear();
        self.action_menu = None;
        self.results.clear();
        self.plan = QueryPlan::Idle;
        self.selected = 0;
        self.scroll_to_selected = false;
        self.search_seq += 1;
        self.awaiting_seq = None;
        self.searching = false;
        self.focus_search = true;
        self.preview_open = self.config.general.preview_default && !quick_switch;
        self.reset_preview();
        self.refresh_quick_items();
        self.plan = analyze_query(&self.query, &self.config, quick_switch);
        self.shown = true;
        self.resize_and_position(ctx);
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        self.shown = false;
        self.action_menu = None;
        self.focus_search = false;
        let _ = self.usage.save(&AppConfig::usage_path());
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    pub(crate) fn open_settings(&mut self, ctx: &egui::Context) {
        if self.shown && self.mode == Mode::Settings {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            return;
        }
        self.settings = self.config.clone();
        self.settings_tab = SettingsTab::General;
        self.settings_selected = 0;
        self.settings_error = None;
        self.settings_buf_key = None;
        self.sync_settings_buffers();
        self.action_menu = None;
        self.mode = Mode::Settings;
        self.shown = true;
        self.focus_search = false;
        self.resize_and_position(ctx);
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn quit(&mut self, ctx: &egui::Context) {
        let _ = self.usage.save(&AppConfig::usage_path());
        let _ = self.config.save();
        {
            let guard = self.index.shared.data.read();
            let _ = guard.save(&AppConfig::index_path());
        }
        self.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn toggle_preview(&mut self, ctx: &egui::Context) {
        if self.mode == Mode::Settings {
            return;
        }
        if !matches!(self.plan, QueryPlan::Files(_)) {
            return;
        }
        self.preview_open = !self.preview_open;
        if self.preview_open {
            self.reset_preview();
        }
        self.resize_and_position(ctx);
        ctx.request_repaint();
    }

    fn set_toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        let secs = if kind == ToastKind::Error { 5 } else { 3 };
        self.toast = Some(Toast {
            kind,
            message: message.into(),
            until: Instant::now() + Duration::from_secs(secs),
        });
    }

    // -----------------------------------------------------------------------------------------
    // Tray menu & hotkeys
    // -----------------------------------------------------------------------------------------

    fn register_hotkeys(&mut self) -> Result<(), String> {
        // Release previous registrations first; otherwise re-registering an unchanged hotkey on
        // a fresh manager can conflict with the old registration.
        self.hotkey_manager = None;
        self.search_hotkey_id = None;
        self.quick_hotkey_id = None;
        let manager =
            GlobalHotKeyManager::new().map_err(|e| format!("Global hotkeys unavailable: {e}"))?;
        let search = HotKey::from_str(&self.config.general.search_hotkey)
            .map_err(|e| format!("Invalid search hotkey: {e}"))?;
        let quick = HotKey::from_str(&self.config.general.quick_switch_hotkey)
            .map_err(|e| format!("Invalid Quick Switch hotkey: {e}"))?;
        let search_id = search.id();
        let quick_id = quick.id();
        // A just-exited instance may hold the Carbon hotkey for a few dozen milliseconds, so
        // retry briefly before reporting a conflict.
        let register_with_retry = |hotkey: HotKey, label: &str| -> Result<(), String> {
            let mut last_err = None;
            for attempt in 0..4 {
                match manager.register(hotkey) {
                    Ok(()) => return Ok(()),
                    Err(err) => {
                        last_err = Some(err);
                        if attempt < 3 {
                            thread::sleep(Duration::from_millis(150));
                        }
                    }
                }
            }
            Err(format!(
                "Could not register {label}: {}",
                last_err.expect("registration attempted")
            ))
        };
        let search_label = self.config.general.search_hotkey.clone();
        register_with_retry(search, &search_label)?;
        let quick_label = self.config.general.quick_switch_hotkey.clone();
        register_with_retry(quick, &quick_label)?;
        self.search_hotkey_id = Some(search_id);
        self.quick_hotkey_id = Some(quick_id);
        self.hotkey_manager = Some(manager);
        self.hotkey_error = None;
        Ok(())
    }

    fn build_tray_menu(&self) -> Menu {
        let lang = self.config.general.language;
        let menu = Menu::new();
        let _ = menu.append(&MenuItem::with_id(
            "show",
            format!(
                "{}  ({})",
                tr(lang, "Open Listary", "打开 Listary"),
                pretty_hotkey(&self.config.general.search_hotkey)
            ),
            true,
            None,
        ));
        let _ = menu.append(&MenuItem::with_id(
            "quickswitch",
            format!(
                "{}  ({})",
                tr(lang, "Quick Switch…", "快速切换…"),
                pretty_hotkey(&self.config.general.quick_switch_hotkey)
            ),
            true,
            None,
        ));
        let _ = menu.append(&MenuItem::with_id(
            "settings",
            tr(lang, "Settings…", "设置…"),
            true,
            None,
        ));
        let _ = menu.append(&PredefinedMenuItem::separator());

        let fav_menu = Submenu::new(tr(lang, "Favorites", "收藏夹"), true);
        let mut fav_count = 0usize;
        for (i, fav) in self.config.favorites.iter().enumerate() {
            let item = MenuItem::with_id(format!("fav:{i}"), fav.display_name(), true, None);
            if fav_menu.append(&item).is_ok() {
                fav_count += 1;
            }
        }
        if fav_count == 0 {
            let _ = fav_menu.append(&MenuItem::with_id(
                "noop",
                tr(lang, "(empty)", "（空）"),
                false,
                None,
            ));
        }
        let _ = menu.append(&fav_menu);

        if !self.config.commands.is_empty() {
            let cmd_menu = Submenu::new(tr(lang, "Commands", "命令"), true);
            for (i, c) in self.config.commands.iter().enumerate() {
                if !c.enabled || c.keyword.is_empty() {
                    continue;
                }
                let item = MenuItem::with_id(
                    format!("cmd:{i}"),
                    format!("{}  ({})", c.title(lang), c.keyword),
                    true,
                    None,
                );
                let _ = cmd_menu.append(&item);
            }
            let _ = menu.append(&cmd_menu);
        }

        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id(
            "rebuild",
            tr(lang, "Rebuild Index", "重建索引"),
            true,
            None,
        ));
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id(
            "quit",
            tr(lang, "Quit ListaryMac", "退出 ListaryMac"),
            true,
            None,
        ));
        menu
    }

    fn rebuild_tray(&mut self, _ctx: &egui::Context) {
        let menu = self.build_tray_menu();
        if let Some(tray) = &self.tray {
            tray.set_menu(Some(Box::new(menu.clone())));
            self.tray_menu = Some(menu);
        } else {
            let mut builder = TrayIconBuilder::new()
                .with_menu(Box::new(menu.clone()))
                .with_tooltip(format!(
                    "ListaryMac — {}",
                    pretty_hotkey(&self.config.general.search_hotkey)
                ))
                .with_menu_on_left_click(true)
                .with_menu_on_right_click(true);
            if let Some(icon) = theme::tray_icon() {
                builder = builder.with_icon_templated(icon);
            }
            match builder.build() {
                Ok(tray) => {
                    self.tray = Some(tray);
                    self.tray_menu = Some(menu);
                }
                Err(err) => eprintln!("[tray] could not create tray icon: {err}"),
            }
        }
    }

    fn handle_menu_event(&mut self, ctx: &egui::Context, id: &str) {
        match id {
            "show" => self.show_launcher(ctx, false),
            "quickswitch" => self.show_launcher(ctx, true),
            "settings" => self.open_settings(ctx),
            "rebuild" => {
                let settings = IndexSettings::from_config(&self.config.index);
                self.scanning = true;
                self.scan_count = 0;
                self.index.configure(&settings);
                self.set_toast(
                    ToastKind::Info,
                    tr(self.lang(), "Rebuilding index…", "正在重建索引…"),
                );
            }
            "quit" => self.quit(ctx),
            "noop" => {}
            other => {
                if let Some(rest) = other.strip_prefix("fav:") {
                    if let Ok(idx) = rest.parse::<usize>()
                        && let Some(fav) = self.config.favorites.get(idx).cloned()
                    {
                        let path = PathBuf::from(&fav.path);
                        if let Err(err) = actions::open_path(&path) {
                            self.set_toast(ToastKind::Error, err.to_string());
                        } else {
                            let kind = actions::kind_of_path(&path);
                            self.usage.record_open(&fav.path, kind);
                            let _ = self.usage.save(&AppConfig::usage_path());
                        }
                    }
                } else if let Some(rest) = other.strip_prefix("cmd:")
                    && let Ok(idx) = rest.parse::<usize>()
                    && let Some(cmd) = self.config.commands.get(idx).cloned()
                {
                    let home = self.home.to_string_lossy().into_owned();
                    if let Err(err) = actions::run_custom_command(&cmd, "", &home) {
                        eprintln!("[tray] command failed: {err:#}");
                    }
                }
            }
        }
    }

    fn poll_app_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.app_events.try_recv() {
            match ev {
                AppEvent::Menu(id) => self.handle_menu_event(ctx, &id),
                AppEvent::Hotkey { id, pressed } => {
                    if !pressed {
                        continue;
                    }
                    if Some(id) == self.search_hotkey_id {
                        self.show_launcher(ctx, false);
                    } else if Some(id) == self.quick_hotkey_id {
                        self.show_launcher(ctx, true);
                    }
                }
            }
        }
    }

    fn poll_index_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.index.events().try_recv() {
            match ev {
                IndexEvent::ScanStarted { token } if token == self.index.current_token() => {
                    self.scanning = true;
                    self.scan_count = 0;
                }
                IndexEvent::ScanProgress { token, count }
                    if token == self.index.current_token() =>
                {
                    self.scan_count = count;
                }
                IndexEvent::ScanFinished {
                    token,
                    count,
                    elapsed_ms,
                    errors,
                } if token == self.index.current_token() => {
                    let _ = count;
                    self.scanning = false;
                    self.last_scan_ms = Some(elapsed_ms);
                    self.last_scan_errors = errors;
                    self.index_dirty = true;
                    self.last_index_save = Instant::now();
                    self.search_dirty = true;
                    self.refresh_quick_items();
                    self.index.request_save(AppConfig::index_path());
                }
                IndexEvent::Updated {
                    added,
                    removed,
                    updated,
                    ..
                } => {
                    if added + removed + updated > 0 {
                        self.index_dirty = true;
                        self.search_dirty = true;
                        self.refresh_quick_items();
                    }
                }
                IndexEvent::Error { message } => {
                    eprintln!("[index] {message}");
                    self.set_toast(ToastKind::Error, message);
                }
                _ => {}
            }
        }
        if self.search_dirty {
            self.search_dirty = false;
            let _ = ctx;
            self.run_search(ctx);
        }
        if self.index_dirty
            && !self.scanning
            && self.last_index_save.elapsed() >= Duration::from_secs(20)
        {
            self.index_dirty = false;
            self.last_index_save = Instant::now();
            self.index.request_save(AppConfig::index_path());
        }
    }

    fn poll_search_responses(&mut self, _ctx: &egui::Context) {
        while let Ok(resp) = self.search_rx.try_recv() {
            if self.awaiting_seq == Some(resp.seq) && resp.seq == self.search_seq {
                self.results = resp.hits;
                self.awaiting_seq = None;
                self.searching = false;
                self.last_search_ms = Some(resp.elapsed_ms);
                self.selected = 0;
                self.scroll_to_selected = true;
                self.action_menu = None;
                self.reset_preview();
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Search orchestration
    // -----------------------------------------------------------------------------------------

    pub(crate) fn lang(&self) -> Lang {
        self.config.general.language
    }

    fn cancel_pending_search(&mut self) {
        self.search_seq += 1;
        self.awaiting_seq = None;
        self.searching = false;
    }

    fn run_search(&mut self, _ctx: &egui::Context) {
        if self.mode == Mode::Settings {
            return;
        }
        let raw = self.query.clone();
        let quick = self.mode == Mode::QuickSwitch;
        let plan = analyze_query(&raw, &self.config, quick);
        self.plan = plan.clone();
        match plan {
            QueryPlan::Idle => {
                self.cancel_pending_search();
                self.results.clear();
                self.refresh_quick_items();
            }
            QueryPlan::Files(fq) => {
                if raw.trim().is_empty() {
                    self.cancel_pending_search();
                    self.results.clear();
                    self.refresh_quick_items();
                    return;
                }
                self.search_seq += 1;
                let seq = self.search_seq;
                self.awaiting_seq = Some(seq);
                self.searching = true;
                let favorites: HashSet<String> = self
                    .config
                    .favorites
                    .iter()
                    .map(|f| f.path.clone())
                    .collect();
                let req = SearchRequest {
                    seq,
                    fq,
                    usage: self.usage.stats.clone(),
                    favorites,
                    limit: self.config.general.max_results,
                    now: now_secs(),
                };
                if self.search_tx.send(req).is_err() {
                    self.searching = false;
                    self.awaiting_seq = None;
                }
            }
            QueryPlan::Web(_) | QueryPlan::Command(_) => {
                self.cancel_pending_search();
                self.results.clear();
            }
        }
    }

    fn on_query_changed(&mut self, ctx: &egui::Context) {
        self.action_menu = None;
        self.selected = 0;
        self.scroll_to_selected = false;
        self.focus_search = false;
        self.reset_preview();
        self.run_search(ctx);
    }

    fn reset_preview(&mut self) {
        self.preview_key.clear();
        self.preview_tex = None;
        self.preview_tex_size = Vec2::ZERO;
        self.preview_text = None;
        self.preview_failed = false;
        self.preview_dir_count = None;
    }

    fn refresh_quick_items(&mut self) {
        let quick_switch = self.mode == Mode::QuickSwitch;
        let mut seen: HashSet<String> = HashSet::new();
        let mut items: Vec<QuickItem> = Vec::new();

        for fav in &self.config.favorites {
            let path = Path::new(&fav.path);
            let meta = std::fs::metadata(path);
            let Ok(meta) = meta else { continue };
            let kind = kind_from_meta(path, &meta);
            if quick_switch && (!meta.is_dir() || kind == EntryKind::App) {
                continue;
            }
            if !seen.insert(fav.path.clone()) {
                continue;
            }
            items.push(QuickItem {
                name: fav.display_name(),
                subtitle: self.friendly_path(&fav.path),
                path: fav.path.clone(),
                kind,
                category: category_from_path(path, kind),
                section: QuickSection::Favorites,
            });
        }

        if quick_switch {
            for p in &self.usage.folder_history {
                if items.len() >= 9 {
                    break;
                }
                if !seen.insert(p.clone()) {
                    continue;
                }
                let path = Path::new(p);
                if !path.is_dir() {
                    continue;
                }
                let kind = actions::kind_of_path(path);
                items.push(QuickItem {
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| p.clone()),
                    subtitle: self.friendly_path(p),
                    path: p.clone(),
                    kind,
                    category: category_from_path(path, kind),
                    section: QuickSection::RecentFolders,
                });
            }
        } else {
            for p in &self.usage.recent_items {
                if items.len() >= 9 {
                    break;
                }
                if !seen.insert(p.clone()) {
                    continue;
                }
                let path = Path::new(p);
                let Ok(meta) = std::fs::metadata(path) else {
                    continue;
                };
                let kind = kind_from_meta(path, &meta);
                items.push(QuickItem {
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| p.clone()),
                    subtitle: self.friendly_path(p),
                    path: p.clone(),
                    kind,
                    category: category_from_path(path, kind),
                    section: QuickSection::Recent,
                });
            }
        }
        self.quick_items = items;
        if self.selected >= self.quick_items.len() {
            self.selected = 0;
        }
    }

    fn friendly_path(&self, path: &str) -> String {
        let home = self.home.to_string_lossy();
        if path == home.as_ref() {
            "~".to_string()
        } else if let Some(rest) = path.strip_prefix(&format!("{home}/")) {
            format!("~/{rest}")
        } else {
            path.to_string()
        }
    }

    fn launcher_item_count(&self) -> usize {
        if let Some(menu) = &self.action_menu {
            return menu.actions.len();
        }
        let raw_empty = self.query.trim().is_empty();
        if self.mode == Mode::QuickSwitch && raw_empty {
            return self.quick_items.len();
        }
        match &self.plan {
            QueryPlan::Idle => self.quick_items.len(),
            QueryPlan::Files(_) => self.results.len(),
            QueryPlan::Web(_) | QueryPlan::Command(_) => 1,
        }
    }

    // -----------------------------------------------------------------------------------------
    // UI entry points (eframe 0.38: logic runs even while the window is hidden)
    // -----------------------------------------------------------------------------------------

    fn poll_events(&mut self, ctx: &egui::Context) {
        self.poll_app_events(ctx);
        self.poll_index_events(ctx);
        self.poll_search_responses(ctx);

        if self.shown
            && !self.quitting
            && self.debug.is_none()
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }

        if let Some(toast) = &self.toast
            && Instant::now() >= toast.until
        {
            self.toast = None;
        }
        if self
            .settings_saved_flash
            .is_some_and(|t| t.elapsed() > Duration::from_secs(2))
        {
            self.settings_saved_flash = None;
        }
        self.schedule_repaint(ctx);
    }

    fn apply_debug_scenario(&mut self) {
        let Some(debug) = self.debug.take() else {
            return;
        };
        let scenario = debug.scenario.clone();
        if let Some(q) = scenario.strip_prefix("query:") {
            self.query = q.to_string();
            self.preview_open = false;
        } else if let Some(q) = scenario.strip_prefix("preview:") {
            self.query = q.to_string();
            self.preview_open = true;
        } else if let Some(q) = scenario.strip_prefix("actions:") {
            self.query = q.to_string();
            self.preview_open = false;
        } else if scenario == "quickswitch" {
            self.mode = Mode::QuickSwitch;
            self.preview_open = false;
            self.refresh_quick_items();
        } else if let Some(tab) = scenario.strip_prefix("settings:") {
            self.mode = Mode::Settings;
            self.settings = self.config.clone();
            self.settings_tab = match tab {
                "filters" => SettingsTab::Filters,
                "commands" => SettingsTab::Commands,
                "web" => SettingsTab::Web,
                "actions" => SettingsTab::Actions,
                "index" => SettingsTab::Index,
                "favorites" => SettingsTab::Favorites,
                "about" => SettingsTab::About,
                _ => SettingsTab::General,
            };
            self.settings_selected = std::env::var("LISTARY_SELECT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            self.settings_buf_key = None;
            self.sync_settings_buffers();
        }
        self.debug = Some(debug);
    }

    /// Returns true when the app should quit (screenshot saved).
    fn debug_tick(&mut self, ctx: &egui::Context) -> bool {
        if self.debug.is_none() {
            return false;
        }
        {
            let d = self.debug.as_mut().unwrap();
            d.frames += 1;
            if d.done.load(Ordering::SeqCst) {
                println!("[debug] screenshot saved: {}", d.shot_path.display());
                return true;
            }
        }
        let scenario = self.debug.as_ref().unwrap().scenario.clone();
        let frames = self.debug.as_ref().unwrap().frames;
        let elapsed = self.debug.as_ref().unwrap().started.elapsed();
        let searching_scenario = scenario.starts_with("query:")
            || scenario.starts_with("preview:")
            || scenario.starts_with("actions:")
            || scenario == "hide_show";

        // Exercises hide → background logic → show_launcher flow (like a global hotkey press).
        if scenario == "hide_show" {
            let hide_frame = self.debug.as_ref().unwrap().hide_frame;
            if frames >= 8 && hide_frame == 0 && self.shown {
                self.hide_window(ctx);
                if let Some(d) = self.debug.as_mut() {
                    d.hide_frame = frames;
                }
            } else if hide_frame > 0 && frames >= hide_frame + 10 && !self.shown {
                self.show_launcher(ctx, false);
                self.query = "report".into();
                self.run_search(ctx);
            }
        }

        if scenario.starts_with("actions:") && frames >= 8 {
            // A background index refresh may re-run the search and close the action menu, so
            // reopen it whenever results are settled and the menu is not showing.
            let needs_open = self.action_menu.is_none()
                && self.awaiting_seq.is_none()
                && !self.searching
                && (!self.results.is_empty() || elapsed > Duration::from_secs(5));
            if needs_open {
                let lang = self.lang();
                let idx = self.selected.min(self.results.len().saturating_sub(1));
                self.open_action_menu(idx, lang);
                if let Some(d) = self.debug.as_mut() {
                    d.action_opened = true;
                    d.action_frame = d.frames;
                }
            }
        }

        // Preview screenshots can select a specific result index with LISTARY_SELECT=<n>.
        if scenario.starts_with("preview:")
            && self.awaiting_seq.is_none()
            && !self.searching
            && !self.results.is_empty()
            && let Some(idx) = std::env::var("LISTARY_SELECT")
                .ok()
                .and_then(|s| s.parse::<usize>().ok())
        {
            let idx = idx.min(self.results.len() - 1);
            if self.selected != idx {
                self.selected = idx;
                self.scroll_to_selected = true;
                self.reset_preview();
            }
        }

        let (action_opened, action_frame, hide_frame) = {
            let d = self.debug.as_ref().unwrap();
            (d.action_opened, d.action_frame, d.hide_frame)
        };
        let results_ready = if searching_scenario {
            self.shown
                && self.awaiting_seq.is_none()
                && !self.searching
                && (!self.results.is_empty() || elapsed > Duration::from_secs(6))
        } else {
            true
        };
        let min_frames = if scenario.starts_with("preview:") {
            22
        } else if searching_scenario {
            14
        } else if scenario == "settings:index" {
            16
        } else {
            10
        };
        // Wait for the background refresh scan so screenshots show the final index status.
        let scan_ready = !self.scanning || elapsed > Duration::from_secs(14);
        let mut ready = results_ready
            && scan_ready
            && frames >= min_frames
            && elapsed > Duration::from_millis(350)
            && (!scenario.starts_with("actions:") || (action_opened && frames >= action_frame + 3));
        if scenario == "hide_show" {
            ready = ready && hide_frame > 0;
        }
        let requested = self.debug.as_ref().unwrap().requested;
        if ready && !requested {
            let shot_path = self.debug.as_ref().unwrap().shot_path.clone();
            let done = self.debug.as_ref().unwrap().done.clone();
            let ctx2 = ctx.clone();
            if let Some(d) = self.debug.as_mut() {
                d.requested = true;
            }
            ctx.request_screenshot(move |image| {
                let [w, h] = image.resolution();
                let mut rgba = Vec::with_capacity(w * h * 4);
                for px in image.pixels() {
                    let [r, g, b, a] = px.to_array();
                    if a == 255 || a == 0 {
                        rgba.extend_from_slice(&[r, g, b, a]);
                    } else {
                        let af = a as f32 / 255.0;
                        rgba.extend_from_slice(&[
                            ((r as f32 / af).min(255.0)) as u8,
                            ((g as f32 / af).min(255.0)) as u8,
                            ((b as f32 / af).min(255.0)) as u8,
                            a,
                        ]);
                    }
                }
                if let Err(err) = image::save_buffer(
                    &shot_path,
                    &rgba,
                    w as u32,
                    h as u32,
                    image::ColorType::Rgba8,
                ) {
                    eprintln!("[debug] could not save screenshot: {err}");
                }
                done.store(true, Ordering::SeqCst);
                ctx2.request_repaint();
            });
        }
        if requested
            && !self.debug.as_ref().unwrap().done.load(Ordering::SeqCst)
            && elapsed > Duration::from_secs(45)
        {
            eprintln!("[debug] screenshot timed out");
            return true;
        }
        ctx.request_repaint_after(Duration::from_millis(30));
        false
    }

    fn schedule_repaint(&self, ctx: &egui::Context) {
        let mut delay: Option<Duration> = None;
        if self.debug.is_some() {
            delay = Some(Duration::from_millis(30));
        }
        if self.shown {
            // Keeps watcher updates flowing and animations (spinner) alive.
            delay = Some(Duration::from_millis(if self.scanning || self.searching {
                90
            } else {
                500
            }));
        }
        if let Some(toast) = &self.toast {
            let remaining = toast.until.saturating_duration_since(Instant::now());
            let d = remaining
                .min(Duration::from_millis(120))
                .max(Duration::from_millis(30));
            delay = Some(delay.map_or(d, |old| old.min(d)));
        }
        if self.searching || self.scanning {
            let d = Duration::from_millis(90);
            delay = Some(delay.map_or(d, |old| old.min(d)));
        }
        if let Some(d) = delay {
            ctx.request_repaint_after(d);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Opening / executing selected items
    // -----------------------------------------------------------------------------------------

    fn record_open(&mut self, path: &str, kind: EntryKind) {
        self.usage.record_open(path, kind);
        let _ = self.usage.save(&AppConfig::usage_path());
        self.refresh_quick_items();
    }

    fn activate_selected(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        if self.mode == Mode::QuickSwitch {
            if self.query.trim().is_empty() {
                if let Some(item) = self.quick_items.get(self.selected).cloned() {
                    self.quick_switch_to(ctx, &item.path);
                }
            } else if let Some(hit) = self.results.get(self.selected).cloned() {
                self.quick_switch_to(ctx, hit.entry.path.as_ref());
            }
            return;
        }
        match self.plan.clone() {
            QueryPlan::Idle => {
                if let Some(item) = self.quick_items.get(self.selected).cloned() {
                    self.open_quick_item(ctx, &item);
                }
            }
            QueryPlan::Web(w) => self.activate_web(ctx, &w),
            QueryPlan::Command(c) => self.activate_command(ctx, &c, lang),
            QueryPlan::Files(_) => {
                if let Some(hit) = self.results.get(self.selected).cloned() {
                    self.open_hit(ctx, &hit, lang);
                }
            }
        }
    }

    fn open_quick_item(&mut self, ctx: &egui::Context, item: &QuickItem) {
        match actions::open_path(Path::new(&item.path)) {
            Ok(()) => {
                self.record_open(&item.path, item.kind);
                self.hide_window(ctx);
            }
            Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
        }
    }

    fn open_hit(&mut self, ctx: &egui::Context, hit: &SearchHit, _lang: Lang) {
        match actions::open_entry(&hit.entry) {
            Ok(()) => {
                self.record_open(hit.entry.path.as_ref(), hit.entry.kind);
                self.hide_window(ctx);
            }
            Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
        }
    }

    fn open_containing_folder(&mut self, ctx: &egui::Context) {
        if self.mode == Mode::QuickSwitch {
            return;
        }
        let target: Option<SearchHit> = match &self.plan {
            QueryPlan::Files(_) => self.results.get(self.selected).cloned(),
            QueryPlan::Idle => None,
            _ => None,
        };
        if let Some(hit) = target {
            self.usage.record_folder_visit(hit.entry.parent());
            let _ = self.usage.save(&AppConfig::usage_path());
            self.refresh_quick_items();
            match actions::open_parent_folder(&hit.entry) {
                Ok(()) => self.hide_window(ctx),
                Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
            }
        } else if let QueryPlan::Idle = self.plan
            && let Some(item) = self.quick_items.get(self.selected).cloned()
        {
            let parent = Path::new(&item.path).parent().map(|p| p.to_path_buf());
            if let Some(parent) = parent {
                let pstr = parent.to_string_lossy().into_owned();
                self.usage.record_folder_visit(&pstr);
                let _ = self.usage.save(&AppConfig::usage_path());
                self.refresh_quick_items();
                match actions::open_path(&parent) {
                    Ok(()) => self.hide_window(ctx),
                    Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
                }
            }
        }
    }

    fn activate_web(&mut self, ctx: &egui::Context, w: &WebPlan) {
        match open::that_detached(&w.url) {
            Ok(()) => self.hide_window(ctx),
            Err(err) => self.set_toast(ToastKind::Error, format!("Could not open browser: {err}")),
        }
    }

    fn activate_command(&mut self, ctx: &egui::Context, plan: &CommandPlan, lang: Lang) {
        let home = self.home.to_string_lossy().into_owned();
        let query = plan.query.as_str();
        match &plan.source {
            CommandSource::Builtin(BuiltinCommand::Options) => self.open_settings(ctx),
            CommandSource::Builtin(cmd) => match actions::run_builtin_command(*cmd, query, &home) {
                Ok(message) => {
                    if matches!(cmd, BuiltinCommand::Mkdir | BuiltinCommand::Touch) {
                        let q = query.trim();
                        let target = actions::resolve_builtin_target(&self.home, q);
                        self.upsert_index_path(&target);
                        self.search_dirty = true;
                    }
                    if let Some(msg) = message {
                        self.set_toast(ToastKind::Success, msg);
                    }
                    if matches!(
                        cmd,
                        BuiltinCommand::Terminal
                            | BuiltinCommand::Hosts
                            | BuiltinCommand::Sleep
                            | BuiltinCommand::Lock
                    ) {
                        self.hide_window(ctx);
                    }
                }
                Err(err) => self.set_toast(ToastKind::Error, format!("{}: {err}", cmd.title(lang))),
            },
            CommandSource::Custom(idx) => {
                let Some(cfg): Option<CommandConfig> = self.config.commands.get(*idx).cloned()
                else {
                    self.set_toast(ToastKind::Error, "Command not found");
                    return;
                };
                match actions::run_custom_command(&cfg, query, &home) {
                    Ok(()) => {
                        self.set_toast(ToastKind::Success, format!("{} ✓", cfg.title(lang)));
                        self.hide_window(ctx);
                    }
                    Err(err) => {
                        self.set_toast(ToastKind::Error, format!("{}: {err}", cfg.title(lang)))
                    }
                }
            }
        }
    }

    fn quick_switch_to(&mut self, ctx: &egui::Context, folder: &str) {
        let lang = self.lang();
        if !macos::is_accessibility_trusted() {
            self.set_toast(
                ToastKind::Error,
                tr(
                    lang,
                    "Quick Switch needs Accessibility permission (System Settings → Privacy & Security → Accessibility).",
                    "快速切换需要“辅助功能”权限（系统设置 → 隐私与安全性 → 辅助功能）。",
                ),
            );
            return;
        }
        let Some(app) = self.last_external_app.clone() else {
            self.set_toast(
                ToastKind::Error,
                tr(
                    lang,
                    "No target file dialog found. Open an Open/Save dialog first, then trigger Quick Switch.",
                    "未找到目标文件对话框。请先打开“打开/存储”对话框，再触发快速切换。",
                ),
            );
            return;
        };
        match macos::perform_quick_switch(&app, Path::new(folder)) {
            Ok(()) => {
                self.usage.record_folder_visit(folder);
                let _ = self.usage.save(&AppConfig::usage_path());
                self.refresh_quick_items();
                self.hide_window(ctx);
            }
            Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Index maintenance helpers
    // -----------------------------------------------------------------------------------------

    fn remove_from_index(&mut self, path: &str, recursive: bool) {
        let removed = {
            let mut guard = self.index.shared.data.write();
            let n = if recursive {
                guard.remove_prefix(path)
            } else if guard.remove(path) {
                1
            } else {
                0
            };
            if n > 0 {
                guard.last_updated = now_secs();
            }
            n
        };
        if removed > 0 {
            self.index.shared.bump_generation();
            self.index_dirty = true;
            self.last_index_save = Instant::now() - Duration::from_secs(19);
        }
    }

    fn upsert_index_path(&mut self, path: &Path) {
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        let kind = kind_from_meta(path, &meta);
        let size = if meta.is_dir() { 0 } else { meta.len() };
        let mtime = meta.modified().map(system_time_to_secs).unwrap_or(0);
        let mut guard = self.index.shared.data.write();
        let depth = guard
            .roots
            .iter()
            .find_map(|r| {
                path.strip_prefix(r)
                    .ok()
                    .map(|rel| rel.components().count().max(1))
            })
            .unwrap_or_else(|| path.components().count().min(60))
            .min(u16::MAX as usize) as u16;
        if let Some(mut fe) = FileEntry::from_path(path, kind, size, mtime, depth) {
            let path_str = fe.path.as_ref();
            let root_start = guard
                .roots
                .iter()
                .filter(|r| {
                    let root = r.trim_end_matches('/');
                    root.is_empty() || path_str == root || path_str.starts_with(&format!("{root}/"))
                })
                .map(|r| r.trim_end_matches('/').to_lowercase().len())
                .max()
                .unwrap_or(0);
            fe.root_start = root_start as u32;
            guard.upsert(fe);
            guard.last_updated = now_secs();
            drop(guard);
            self.index.shared.bump_generation();
            self.index_dirty = true;
            self.last_index_save = Instant::now() - Duration::from_secs(19);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Selection helpers (copy path / favorite)
    // -----------------------------------------------------------------------------------------

    fn selected_entry(&self) -> Option<FileEntry> {
        match &self.plan {
            QueryPlan::Files(_) if self.mode != Mode::QuickSwitch => {
                self.results.get(self.selected).map(|h| h.entry.clone())
            }
            _ => None,
        }
    }

    fn copy_selected_path(&mut self, ctx: &egui::Context, _lang: Lang) {
        let path = self
            .selected_entry()
            .map(|e| e.path.to_string())
            .or_else(|| {
                if self.mode == Mode::QuickSwitch && self.query.trim().is_empty() {
                    self.quick_items.get(self.selected).map(|q| q.path.clone())
                } else if matches!(self.plan, QueryPlan::Idle) {
                    self.quick_items.get(self.selected).map(|q| q.path.clone())
                } else {
                    None
                }
            });
        if let Some(path) = path {
            match macos::copy_text_to_clipboard(&path) {
                Ok(()) => self.set_toast(
                    ToastKind::Success,
                    tr(
                        self.lang(),
                        "Path copied to clipboard",
                        "路径已复制到剪贴板",
                    ),
                ),
                Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
            }
        }
        let _ = ctx;
    }

    fn toggle_favorite_selected(&mut self, ctx: &egui::Context) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let added = self.config.toggle_favorite(entry.path.as_ref());
        let _ = self.config.save();
        self.settings = self.config.clone();
        self.rebuild_tray(ctx);
        self.refresh_quick_items();
        let lang = self.lang();
        if added {
            self.set_toast(
                ToastKind::Success,
                format!(
                    "{}: {}",
                    tr(lang, "Added to Favorites", "已添加到收藏夹"),
                    entry.name()
                ),
            );
        } else {
            self.set_toast(
                ToastKind::Info,
                format!(
                    "{}: {}",
                    tr(lang, "Removed from Favorites", "已从收藏夹移除"),
                    entry.name()
                ),
            );
        }
        self.search_dirty = true;
    }

    // -----------------------------------------------------------------------------------------
    // Action menu
    // -----------------------------------------------------------------------------------------

    fn open_action_menu(&mut self, idx: usize, lang: Lang) {
        let Some(hit) = self.results.get(idx).cloned() else {
            return;
        };
        let entry = hit.entry;
        let mut actions: Vec<ActionEntry> = Vec::new();
        let t = |en: &'static str, zh: &'static str| tr(lang, en, zh).to_string();

        actions.push(ActionEntry {
            cmd: ActionCommand::Open,
            title: t("Open", "打开"),
            hint: "↵".into(),
            danger: false,
            separator_before: false,
        });
        actions.push(ActionEntry {
            cmd: ActionCommand::OpenContainingFolder,
            title: t("Open Containing Folder", "打开所在文件夹"),
            hint: "⌘↵".into(),
            danger: false,
            separator_before: false,
        });
        actions.push(ActionEntry {
            cmd: ActionCommand::CopyPath,
            title: t("Copy Path", "复制路径"),
            hint: "⌘⇧C".into(),
            danger: false,
            separator_before: true,
        });
        actions.push(ActionEntry {
            cmd: ActionCommand::CopyFile,
            title: t("Copy", "复制"),
            hint: String::new(),
            danger: false,
            separator_before: false,
        });
        actions.push(ActionEntry {
            cmd: ActionCommand::CutFile,
            title: t("Cut", "剪切"),
            hint: String::new(),
            danger: false,
            separator_before: false,
        });
        if self.file_clipboard.has_items() {
            let paste_name = if entry.kind.accepts_drop() {
                entry.name().to_string()
            } else {
                Path::new(entry.parent())
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "/".to_string())
            };
            actions.push(ActionEntry {
                cmd: ActionCommand::Paste,
                title: format!("{} “{}”", t("Paste into", "粘贴到"), paste_name),
                hint: String::new(),
                danger: false,
                separator_before: false,
            });
        }
        actions.push(ActionEntry {
            cmd: ActionCommand::Trash,
            title: t("Move to Trash", "移到废纸篓"),
            hint: "⌫".into(),
            danger: true,
            separator_before: true,
        });
        let is_fav = self.config.is_favorite(entry.path.as_ref());
        actions.push(ActionEntry {
            cmd: ActionCommand::ToggleFavorite,
            title: if is_fav {
                t("Remove from Favorites", "从收藏夹移除")
            } else {
                t("Add to Favorites", "添加到收藏夹")
            },
            hint: "⌘D".into(),
            danger: false,
            separator_before: true,
        });
        actions.push(ActionEntry {
            cmd: ActionCommand::OpenInTerminal,
            title: t("Open in Terminal", "在终端中打开"),
            hint: String::new(),
            danger: false,
            separator_before: false,
        });
        let mut first_custom = true;
        for (i, a) in self.config.actions.iter().enumerate() {
            if !a.enabled {
                continue;
            }
            actions.push(ActionEntry {
                cmd: ActionCommand::Custom(i),
                title: a.title(lang).to_string(),
                hint: String::new(),
                danger: false,
                separator_before: first_custom,
            });
            first_custom = false;
        }
        self.action_menu = Some(ActionMenuState {
            entry,
            actions,
            selected: 0,
        });
    }

    fn execute_action(
        &mut self,
        ctx: &egui::Context,
        cmd: ActionCommand,
        entry: &FileEntry,
        lang: Lang,
    ) {
        let path_str = entry.path.to_string();
        let path = Path::new(path_str.as_str());
        match cmd {
            ActionCommand::Open => match actions::open_entry(entry) {
                Ok(()) => {
                    self.record_open(&path_str, entry.kind);
                    self.hide_window(ctx);
                }
                Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
            },
            ActionCommand::OpenContainingFolder => {
                self.usage.record_folder_visit(entry.parent());
                let _ = self.usage.save(&AppConfig::usage_path());
                self.refresh_quick_items();
                match actions::open_parent_folder(entry) {
                    Ok(()) => self.hide_window(ctx),
                    Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
                }
            }
            ActionCommand::CopyPath => match macos::copy_text_to_clipboard(&path_str) {
                Ok(()) => self.set_toast(
                    ToastKind::Success,
                    tr(lang, "Path copied to clipboard", "路径已复制到剪贴板"),
                ),
                Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
            },
            ActionCommand::CopyFile => {
                self.file_clipboard = FileClipboard {
                    paths: vec![path_str.clone()],
                    cut: false,
                };
                let _ = macos::copy_files_to_system_clipboard(&self.file_clipboard.paths);
                self.set_toast(
                    ToastKind::Success,
                    format!(
                        "{}: {} — {}",
                        tr(lang, "Copied", "已复制"),
                        entry.name(),
                        tr(
                            lang,
                            "use Paste on a destination folder",
                            "在目标文件夹上选择“粘贴”"
                        ),
                    ),
                );
            }
            ActionCommand::CutFile => {
                self.file_clipboard = FileClipboard {
                    paths: vec![path_str.clone()],
                    cut: true,
                };
                self.set_toast(
                    ToastKind::Info,
                    format!(
                        "{}: {} — {}",
                        tr(lang, "Cut", "已剪切"),
                        entry.name(),
                        tr(
                            lang,
                            "use Paste on a destination folder",
                            "在目标文件夹上选择“粘贴”"
                        ),
                    ),
                );
            }
            ActionCommand::Paste => {
                let target_dir = if entry.kind.accepts_drop() {
                    PathBuf::from(&path_str)
                } else {
                    PathBuf::from(entry.parent())
                };
                let clip = self.file_clipboard.clone();
                match actions::paste_into(&clip, &target_dir) {
                    Ok(created) => {
                        if clip.cut {
                            for src in &clip.paths {
                                self.remove_from_index(src, Path::new(src).is_dir());
                            }
                            self.file_clipboard = FileClipboard::default();
                        }
                        for dest in &created {
                            self.upsert_index_path(dest);
                        }
                        self.set_toast(
                            ToastKind::Success,
                            format!(
                                "{} {} {} → {}",
                                tr(lang, "Pasted", "已粘贴"),
                                created.len(),
                                tr(lang, "item(s)", "个项目"),
                                self.friendly_path(&target_dir.to_string_lossy()),
                            ),
                        );
                        self.refresh_quick_items();
                        self.search_dirty = true;
                    }
                    Err(err) => self.set_toast(
                        ToastKind::Error,
                        format!("{}: {err}", tr(lang, "Paste failed", "粘贴失败")),
                    ),
                }
            }
            ActionCommand::Trash => match actions::move_to_trash(path) {
                Ok(()) => {
                    self.remove_from_index(&path_str, entry.kind.is_dir_like());
                    self.usage.forget_path(&path_str);
                    let _ = self.usage.save(&AppConfig::usage_path());
                    if self.config.is_favorite(&path_str) {
                        self.config.toggle_favorite(&path_str);
                        let _ = self.config.save();
                        self.settings = self.config.clone();
                        self.rebuild_tray(ctx);
                    }
                    self.refresh_quick_items();
                    self.set_toast(
                        ToastKind::Success,
                        format!(
                            "{}: {}",
                            tr(lang, "Moved to Trash", "已移到废纸篓"),
                            entry.name()
                        ),
                    );
                    self.search_dirty = true;
                }
                Err(err) => self.set_toast(
                    ToastKind::Error,
                    format!(
                        "{}: {err}",
                        tr(lang, "Could not move to Trash", "无法移到废纸篓")
                    ),
                ),
            },
            ActionCommand::ToggleFavorite => {
                let added = self.config.toggle_favorite(&path_str);
                let _ = self.config.save();
                self.settings = self.config.clone();
                self.rebuild_tray(ctx);
                self.refresh_quick_items();
                if added {
                    self.set_toast(
                        ToastKind::Success,
                        format!(
                            "{}: {}",
                            tr(lang, "Added to Favorites", "已添加到收藏夹"),
                            entry.name()
                        ),
                    );
                } else {
                    self.set_toast(
                        ToastKind::Info,
                        format!(
                            "{}: {}",
                            tr(lang, "Removed from Favorites", "已从收藏夹移除"),
                            entry.name()
                        ),
                    );
                }
                self.search_dirty = true;
            }
            ActionCommand::OpenInTerminal => {
                let target = if entry.kind.accepts_drop() || entry.kind == EntryKind::Dir {
                    path.to_path_buf()
                } else {
                    PathBuf::from(entry.parent())
                };
                match actions::open_in_terminal(&target) {
                    Ok(()) => {
                        self.usage.record_folder_visit(&target.to_string_lossy());
                        let _ = self.usage.save(&AppConfig::usage_path());
                        self.refresh_quick_items();
                        self.hide_window(ctx);
                    }
                    Err(err) => self.set_toast(ToastKind::Error, err.to_string()),
                }
            }
            ActionCommand::Custom(idx) => {
                let Some(cfg) = self.config.actions.get(idx).cloned() else {
                    self.set_toast(ToastKind::Error, "Action not found");
                    return;
                };
                match actions::run_custom_action(&cfg, entry) {
                    Ok(()) => {
                        self.set_toast(ToastKind::Success, format!("{} ✓", cfg.title(lang)));
                        self.hide_window(ctx);
                    }
                    Err(err) => {
                        self.set_toast(ToastKind::Error, format!("{}: {err}", cfg.title(lang)))
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Settings application
    // -----------------------------------------------------------------------------------------

    pub(crate) fn sync_settings_buffers(&mut self) {
        let key = (self.settings_tab, self.settings_selected);
        if self.settings_buf_key == Some(key) {
            return;
        }
        self.settings_buf_key = Some(key);
        match self.settings_tab {
            SettingsTab::Filters => {
                if let Some(f) = self.settings.filters.get(self.settings_selected) {
                    self.settings_ext_buf = f.extensions.join("; ");
                    self.settings_scope_buf = f.scope.join("\n");
                } else {
                    self.settings_ext_buf.clear();
                    self.settings_scope_buf.clear();
                }
            }
            SettingsTab::Index => {
                self.settings_excl_names_buf = self.settings.index.exclude_names.join(", ");
                self.settings_excl_paths_buf = self.settings.index.exclude_paths.join("\n");
            }
            _ => {}
        }
    }

    pub(crate) fn switch_settings_tab(&mut self, tab: SettingsTab) {
        self.settings_tab = tab;
        self.settings_selected = 0;
        self.settings_error = None;
        self.settings_buf_key = None;
        self.sync_settings_buffers();
    }

    /// Validate, persist and apply pending settings. Returns false (and sets `settings_error`)
    /// when validation fails.
    pub(crate) fn apply_settings_from_ui(
        &mut self,
        ctx: &egui::Context,
        close_after: bool,
    ) -> bool {
        if let Err(err) = validate_settings(&self.settings) {
            self.settings_error = Some(err);
            return false;
        }
        self.settings.sanitize();
        let old = self.config.clone();
        let new = self.settings.clone();
        self.config = new.clone();
        self.settings = new.clone();
        self.settings_error = None;

        if let Err(err) = self.config.save() {
            self.set_toast(ToastKind::Error, format!("Could not save config: {err:#}"));
        }
        let mut applied_hotkeys = true;
        if (old.general.search_hotkey != new.general.search_hotkey
            || old.general.quick_switch_hotkey != new.general.quick_switch_hotkey)
            && let Err(err) = self.register_hotkeys()
        {
            // Roll back to the previously working hotkeys instead of leaving the user
            // without any global hotkey after a conflict.
            self.config.general.search_hotkey = old.general.search_hotkey.clone();
            self.config.general.quick_switch_hotkey = old.general.quick_switch_hotkey.clone();
            self.settings.general.search_hotkey = old.general.search_hotkey.clone();
            self.settings.general.quick_switch_hotkey = old.general.quick_switch_hotkey.clone();
            let _ = self.config.save();
            let _ = self.register_hotkeys();
            self.hotkey_error = Some(err.clone());
            self.set_toast(
                ToastKind::Error,
                format!(
                    "{err} — {}",
                    tr(self.lang(), "kept previous hotkeys", "已保留原来的热键")
                ),
            );
            applied_hotkeys = false;
        }
        if applied_hotkeys {
            self.hotkey_error = None;
        }
        let mut had_issue = !applied_hotkeys;
        if old.index != new.index {
            let settings = IndexSettings::from_config(&new.index);
            self.scanning = true;
            self.scan_count = 0;
            self.index.configure(&settings);
            self.search_dirty = true;
        }
        if old.general.start_at_login != new.general.start_at_login
            && let Err(err) = macos::set_launch_at_login(new.general.start_at_login)
        {
            had_issue = true;
            self.set_toast(ToastKind::Error, format!("Launch at login: {err:#}"));
        }
        self.rebuild_tray(ctx);
        self.refresh_quick_items();
        self.search_dirty = true;

        if close_after {
            self.settings_saved_flash = None;
            self.toast = None;
            self.mode = Mode::Launcher;
            self.query.clear();
            self.results.clear();
            self.plan = QueryPlan::Idle;
            self.preview_open = self.config.general.preview_default;
            self.hide_window(ctx);
        } else {
            self.settings_saved_flash = Some(Instant::now());
            if !had_issue {
                self.set_toast(
                    ToastKind::Success,
                    tr(self.lang(), "Settings saved", "设置已保存"),
                );
            }
        }
        ctx.request_repaint();
        true
    }

    pub(crate) fn rebuild_index_now(&mut self, ctx: &egui::Context) {
        if self.settings != self.config && !self.apply_settings_from_ui(ctx, false) {
            return;
        }
        let settings = IndexSettings::from_config(&self.config.index);
        self.scanning = true;
        self.scan_count = 0;
        self.index.configure(&settings);
        self.set_toast(
            ToastKind::Info,
            tr(self.lang(), "Rebuilding index…", "正在重建索引…"),
        );
    }

    // -----------------------------------------------------------------------------------------
    // Painting helpers: shared widgets
    // -----------------------------------------------------------------------------------------

    fn draw_toast(&self, ui: &Ui, footer_bottom: f32) {
        let Some(toast) = &self.toast else { return };
        if Instant::now() >= toast.until {
            return;
        }
        let ctx = ui.ctx();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            Id::unique("listary_toast"),
        ));
        let full = ctx.content_rect();
        let font = FontId::proportional(13.0);
        let max_text_w = (full.width() - 120.0).max(200.0);
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = max_text_w;
        job.append(
            &toast.message,
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color: theme::TEXT,
                ..Default::default()
            },
        );
        let galley = painter.layout_job(job);
        let text_size = galley.size();
        let (dot_color, dot_glyph) = match toast.kind {
            ToastKind::Info => (theme::ACCENT, "i"),
            ToastKind::Success => (theme::SUCCESS, "✓"),
            ToastKind::Error => (theme::DANGER, "!"),
        };
        let pad_x = 16.0;
        let w = (text_size.x + 42.0 + pad_x * 2.0).min(full.width() - 40.0);
        let h = (text_size.y + 18.0).max(38.0);
        let y = (footer_bottom - h - 12.0).max(full.top() + 8.0);
        let rect = Rect::from_min_size(pos2(full.center().x - w * 0.5, y), vec2(w, h));
        painter.rect_filled(
            rect.translate(vec2(0.0, 4.0)),
            CornerRadius::same(12),
            Color32::from_black_alpha(80),
        );
        painter.rect_filled(rect, CornerRadius::same(12), theme::BG_ELEVATED);
        painter.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        let dc = pos2(rect.left() + pad_x + 6.0, rect.center().y);
        painter.circle_filled(
            dc,
            8.0,
            Color32::from_rgba_unmultiplied(dot_color.r(), dot_color.g(), dot_color.b(), 50),
        );
        painter.text(
            dc,
            Align2::CENTER_CENTER,
            dot_glyph,
            FontId::proportional(11.0),
            dot_color,
        );
        painter.galley(
            pos2(
                rect.left() + pad_x + 24.0,
                rect.center().y - text_size.y * 0.5,
            ),
            galley,
            theme::TEXT,
        );
    }
}

fn category_from_path(path: &Path, kind: EntryKind) -> Category {
    match kind {
        EntryKind::Dir => Category::Folder,
        EntryKind::App => Category::App,
        EntryKind::File => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            Category::from_ext(&crate::model::extension_of(&name))
        }
    }
}

fn kind_from_meta(path: &Path, meta: &std::fs::Metadata) -> EntryKind {
    if meta.is_dir() {
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_lowercase().ends_with(".app"))
        {
            EntryKind::App
        } else {
            EntryKind::Dir
        }
    } else {
        EntryKind::File
    }
}

fn validate_settings(cfg: &AppConfig) -> Result<(), String> {
    // Hotkeys
    for (label, value) in [
        ("Search hotkey", &cfg.general.search_hotkey),
        ("Quick Switch hotkey", &cfg.general.quick_switch_hotkey),
    ] {
        HotKey::from_str(value).map_err(|e| format!("{label} “{value}” is invalid: {e}"))?;
    }
    if cfg.general.search_hotkey == cfg.general.quick_switch_hotkey {
        return Err("Search and Quick Switch hotkeys must be different".into());
    }

    // Web keywords
    let mut seen: HashSet<String> = HashSet::new();
    for w in &cfg.web_searches {
        if !w.enabled {
            continue;
        }
        let kw = w.keyword.trim().to_lowercase();
        if kw.is_empty() {
            return Err("Enabled web searches need a keyword".into());
        }
        if crate::query::builtin_by_keyword(&kw).is_some() {
            return Err(format!(
                "Web keyword “{kw}” is reserved by a built-in command"
            ));
        }
        if !seen.insert(kw.clone()) {
            return Err(format!("Duplicate web search keyword “{kw}”"));
        }
        if w.url_template.trim().is_empty() {
            return Err(format!("Web search “{kw}” needs a URL"));
        }
    }

    // Commands
    let mut cmd_seen: HashSet<String> = HashSet::new();
    for c in &cfg.commands {
        if !c.enabled {
            continue;
        }
        let kw = c.keyword.trim().to_lowercase();
        if kw.is_empty() {
            return Err("Enabled commands need a keyword".into());
        }
        if crate::query::builtin_by_keyword(&kw).is_some() {
            return Err(format!(
                "Command keyword “{kw}” is reserved by a built-in command (terminal, cmd, opt, mkdir, touch, hosts, sleep, lock)"
            ));
        }
        if seen.contains(&kw) {
            return Err(format!(
                "Command keyword “{kw}” conflicts with a web search keyword"
            ));
        }
        if !cmd_seen.insert(kw.clone()) {
            return Err(format!("Duplicate command keyword “{kw}”"));
        }
        if c.program.trim().is_empty() {
            return Err(format!("Command “{kw}” needs a program"));
        }
    }

    // Actions
    for a in &cfg.actions {
        if a.enabled && a.program.trim().is_empty() {
            return Err(format!("Action “{}” needs a program", a.title(Lang::En)));
        }
    }

    // Filters
    let mut filter_seen: HashSet<String> = HashSet::new();
    for f in &cfg.filters {
        if !f.enabled {
            continue;
        }
        let kw = f.keyword.trim().to_lowercase();
        if kw.is_empty() {
            return Err("Enabled filters need a keyword".into());
        }
        if kw.contains(':') || kw.contains(char::is_whitespace) {
            return Err(format!(
                "Filter keyword “{kw}” must not contain spaces or colons"
            ));
        }
        if !filter_seen.insert(kw.clone()) {
            return Err(format!("Duplicate filter keyword “{kw}”"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Time formatting helpers
// ---------------------------------------------------------------------------------------------

pub fn format_meta_date(ts: i64, lang: Lang) -> String {
    if ts <= 0 {
        return "—".into();
    }
    let t = Local.timestamp_opt(ts, 0).single();
    let Some(t) = t else { return "—".into() };
    let now = Local::now();
    if t.date_naive() == now.date_naive() {
        let label = match lang {
            Lang::Zh => "今天",
            Lang::En => "Today",
        };
        format!("{label} {}", t.format("%H:%M"))
    } else if t.year() == now.year() {
        t.format("%b %d").to_string()
    } else {
        t.format("%Y-%m-%d").to_string()
    }
}

pub fn format_full_datetime(ts: i64) -> String {
    if ts <= 0 {
        return "—".into();
    }
    match Local.timestamp_opt(ts, 0).single() {
        Some(t) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => "—".into(),
    }
}

pub fn format_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Renders a highlighted, single-line file name into a `LayoutJob` truncated with an ellipsis.
pub fn highlighted_name_job(
    name: &str,
    highlights: &[(usize, usize)],
    font_size: f32,
    max_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = max_width.max(20.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');

    let normal = egui::TextFormat {
        font_id: FontId::proportional(font_size),
        color: theme::TEXT,
        ..Default::default()
    };
    let hl = egui::TextFormat {
        font_id: FontId::proportional(font_size),
        color: Color32::from_rgb(224, 237, 255),
        background: Color32::from_rgb(46, 78, 138),
        ..Default::default()
    };

    let mut buf = String::new();
    let mut buf_hl = false;
    let mut started = false;
    for (ci, ch) in name.chars().enumerate() {
        let is_hl = highlights.iter().any(|(s, e)| ci >= *s && ci < *e);
        if started && is_hl != buf_hl {
            job.append(&buf, 0.0, if buf_hl { hl.clone() } else { normal.clone() });
            buf.clear();
        }
        buf_hl = is_hl;
        started = true;
        buf.push(ch);
    }
    if !buf.is_empty() {
        job.append(&buf, 0.0, if buf_hl { hl } else { normal });
    }
    job
}

/// Draw the magnifier glyph used in the search bar and empty states.
pub fn paint_magnifier(painter: &egui::Painter, rect: Rect, color: Color32, stroke: f32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.32;
    let center = pos2(c.x - r * 0.25, c.y - r * 0.25);
    painter.circle_stroke(center, r, Stroke::new(stroke, color));
    let start = pos2(center.x + r * 0.72, center.y + r * 0.72);
    let end = pos2(c.x + r * 0.95, c.y + r * 0.95);
    painter.line_segment([start, end], Stroke::new(stroke * 1.1, color));
}

fn paint_pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32, border: Color32) {
    // Fixed-size, manually painted pill: unlike a Frame this never stretches to fill a
    // right-to-left layout cell.
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.0), fg);
    let size = vec2(galley.size().x + 22.0, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    p.galley(
        pos2(rect.left() + 11.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
}

/// Row painting shared by search results and Quick Access. All geometry is absolute within `rect`.
#[allow(clippy::too_many_arguments)]
fn paint_row(
    ui: &Ui,
    rect: Rect,
    selected: bool,
    hovered: bool,
    category: Category,
    name_job: egui::text::LayoutJob,
    subtitle: &str,
    meta1: &str,
    meta2: &str,
    trailing_action: bool,
) -> Rect {
    let painter = ui.painter();
    let row = rect.shrink2(vec2(8.0, 2.0));
    let rr = CornerRadius::same(10);
    if selected {
        painter.rect_filled(row, rr, Color32::from_rgb(36, 51, 82));
        painter.rect_stroke(
            row,
            rr,
            Stroke::new(1.0, Color32::from_rgb(72, 102, 160)),
            egui::StrokeKind::Inside,
        );
        let bar = Rect::from_min_size(
            pos2(row.left() + 2.0, row.top() + 10.0),
            vec2(3.0, row.height() - 20.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), theme::ACCENT);
    } else if hovered {
        painter.rect_filled(row, rr, theme::BG_HOVER.gamma_multiply(0.75));
    }

    let icon_size = 34.0;
    let icon_rect = Rect::from_center_size(
        pos2(row.left() + 32.0, row.center().y),
        Vec2::splat(icon_size),
    );
    theme::paint_category_icon_at(painter, icon_rect, category);

    let meta_w = 238.0;
    let text_left = row.left() + 58.0;
    let text_right = (row.right() - meta_w - 8.0).max(text_left + 60.0);
    let name_pos = pos2(text_left, row.top() + 8.0);
    let galley = painter.layout_job(name_job);
    painter.galley(name_pos, galley, theme::TEXT);

    // Subtitle (parent folder), truncated to fit.
    let sub_w = (text_right - text_left).max(40.0);
    let mut sub_job = egui::text::LayoutJob::default();
    sub_job.wrap.max_width = sub_w;
    sub_job.wrap.max_rows = 1;
    sub_job.wrap.break_anywhere = true;
    sub_job.wrap.overflow_character = Some('…');
    sub_job.append(
        subtitle,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(12.0),
            color: theme::TEXT_MUTED,
            ..Default::default()
        },
    );
    let sub_galley = painter.layout_job(sub_job);
    painter.galley(
        pos2(text_left, row.top() + 29.0),
        sub_galley,
        theme::TEXT_MUTED,
    );

    // Right-hand metadata columns.
    let right = row.right() - 14.0;
    if !meta2.is_empty() {
        painter.text(
            pos2(right, row.center().y),
            Align2::RIGHT_CENTER,
            meta2,
            FontId::proportional(11.5),
            theme::TEXT_MUTED,
        );
    }
    if !meta1.is_empty() {
        painter.text(
            pos2(right - 92.0, row.center().y),
            Align2::RIGHT_CENTER,
            meta1,
            FontId::proportional(12.0),
            theme::TEXT_DIM,
        );
    }
    if trailing_action {
        let a = pos2(row.right() - 8.0, row.center().y);
        let _ = a;
    }
    row
}

impl eframe::App for ListaryApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events(ctx);
        if self.debug.is_some() && self.debug_tick(ctx) {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Best-effort persistence for exits that bypass the tray Quit item (e.g. Cmd+Q, logout).
        let _ = self.usage.save(&AppConfig::usage_path());
        let _ = self.config.save();
        if let Some(guard) = self.index.shared.data.try_read() {
            let _ = guard.save(&AppConfig::index_path());
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if !self.shown {
            return;
        }
        let footer_bottom = if self.mode == Mode::Settings {
            self.settings_ui(ui);
            ui.max_rect().bottom() - 10.0
        } else {
            self.launcher_ui(ui);
            ui.max_rect().bottom() - 42.0
        };
        self.draw_toast(ui, footer_bottom);
    }
}

// ---------------------------------------------------------------------------------------------
// eframe::App implementation
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_validate() {
        assert!(validate_settings(&AppConfig::default()).is_ok());
    }

    #[test]
    fn settings_validation_catches_duplicates_and_reserved_keywords() {
        let mut cfg = AppConfig::default();
        cfg.web_searches.push(crate::config::WebSearchConfig {
            enabled: true,
            keyword: "g".into(),
            title_en: "Dup".into(),
            title_zh: "Dup".into(),
            url_template: "https://example.com/?q={query}".into(),
        });
        assert!(validate_settings(&cfg).unwrap_err().contains("Duplicate"));

        let mut cfg = AppConfig::default();
        cfg.commands.push(CommandConfig {
            enabled: true,
            keyword: "opt".into(),
            title_en: "Conflict".into(),
            title_zh: "冲突".into(),
            program: "/usr/bin/true".into(),
            args: String::new(),
            workdir: String::new(),
            silent: false,
            admin: false,
        });
        assert!(validate_settings(&cfg).unwrap_err().contains("reserved"));

        let mut cfg = AppConfig::default();
        cfg.commands.push(CommandConfig {
            enabled: true,
            keyword: "mycmd".into(),
            title_en: "No program".into(),
            title_zh: "无程序".into(),
            program: String::new(),
            args: String::new(),
            workdir: String::new(),
            silent: false,
            admin: false,
        });
        assert!(validate_settings(&cfg).is_err());

        let mut cfg = AppConfig::default();
        cfg.general.search_hotkey = "NotAKey".into();
        assert!(validate_settings(&cfg).is_err());
    }

    #[test]
    fn count_formatting() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1000), "1,000");
        assert_eq!(format_count(140442), "140,442");
        assert_eq!(format_count(1234567), "1,234,567");
    }

    #[test]
    fn highlight_job_preserves_text_and_ranges() {
        let job = highlighted_name_job("Annual Report.pdf", &[(0, 6), (7, 8)], 15.0, 300.0);
        assert_eq!(job.text, "Annual Report.pdf");
        assert!(job.sections.len() >= 3);
        assert!(
            job.sections
                .iter()
                .any(|s| s.format.background != Color32::TRANSPARENT)
        );
    }
}
