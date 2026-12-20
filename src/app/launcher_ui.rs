//! Launcher overlay: search bar, filter chips, results, Quick Access, action menu and preview.

use super::*;

const SEARCH_H: f32 = 70.0;
const CHIPS_H: f32 = 38.0;
const FOOTER_H: f32 = 36.0;
const ROW_H: f32 = 52.0;

fn friendly_path_str(path: &str, home: &Path) -> String {
    let home_s = home.to_string_lossy();
    if path == home_s.as_ref() {
        "~".to_string()
    } else if let Some(rest) = path.strip_prefix(&format!("{home_s}/")) {
        format!("~/{rest}")
    } else {
        path.to_string()
    }
}

fn row_meta(entry: &FileEntry, lang: Lang) -> (String, String) {
    let meta1 = match entry.kind {
        EntryKind::Dir => tr(lang, "Folder", "文件夹").to_string(),
        EntryKind::App => tr(lang, "Application", "应用程序").to_string(),
        EntryKind::File => {
            if entry.ext.is_empty() {
                human_size(entry.size)
            } else {
                format!("{} · {}", entry.ext.to_uppercase(), human_size(entry.size))
            }
        }
    };
    (meta1, format_meta_date(entry.mtime, lang))
}

pub(super) fn paint_elided(
    painter: &egui::Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = max_width.max(30.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    let galley = painter.layout_job(job);
    let rect = anchor.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
}

fn bg_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn secondary_small_button(ui: &mut Ui, label: &str) -> egui::Response {
    let btn = Button::new(RichText::new(label).size(12.0).color(theme::TEXT_DIM))
        .fill(theme::BG_INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER_SOFT))
        .corner_radius(13)
        .min_size(vec2(104.0, 28.0));
    ui.add(btn)
}

fn selection_fill(selected: bool, hovered: bool, danger: bool) -> Color32 {
    if selected {
        if danger {
            Color32::from_rgb(78, 42, 48)
        } else {
            Color32::from_rgb(36, 51, 82)
        }
    } else if hovered {
        theme::BG_HOVER
    } else {
        Color32::TRANSPARENT
    }
}

impl ListaryApp {
    // -----------------------------------------------------------------------------------------
    // Keyboard handling (runs before widgets so TextEdit doesn't swallow navigation keys)
    // -----------------------------------------------------------------------------------------

    fn handle_launcher_keys(&mut self, ctx: &egui::Context, lang: Lang, qs: bool) {
        let search_id = Id::unique("listary_search");

        // ---- Action menu navigation ----
        if let Some(menu) = self.action_menu.clone() {
            let mut delta: isize = 0;
            if ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::ArrowDown)
                    || i.consume_key(Modifiers::CTRL, Key::N)
            }) {
                delta += 1;
            }
            if ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::ArrowUp)
                    || i.consume_key(Modifiers::CTRL, Key::P)
            }) {
                delta -= 1;
            }
            let back = ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::NONE, Key::ArrowLeft)
                    || i.consume_key(Modifiers::NONE, Key::Backspace)
            });
            let run = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if back {
                self.action_menu = None;
                self.focus_search = true;
                return;
            }
            if delta != 0 && !menu.actions.is_empty() {
                let n = menu.actions.len() as isize;
                let next = ((menu.selected as isize + delta).rem_euclid(n)) as usize;
                if let Some(m) = self.action_menu.as_mut() {
                    m.selected = next;
                }
                return;
            }
            if run && let Some(action) = menu.actions.get(menu.selected) {
                let cmd = action.cmd.clone();
                let entry = menu.entry.clone();
                self.action_menu = None;
                self.execute_action(ctx, cmd, &entry, lang);
            }
            return;
        }

        // ---- Global launcher shortcuts ----
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.hide_window(ctx);
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma)) {
            self.open_settings(ctx);
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::P)) {
            self.toggle_preview(ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::C)) {
            self.copy_selected_path(ctx, lang);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::D)) {
            self.toggle_favorite_selected(ctx);
        }

        // ---- Result navigation ----
        let mut delta: isize = 0;
        if ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::ArrowDown) || i.consume_key(Modifiers::CTRL, Key::N)
        }) {
            delta += 1;
        }
        if ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::ArrowUp) || i.consume_key(Modifiers::CTRL, Key::P)
        }) {
            delta -= 1;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageDown)) {
            delta += 8;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageUp)) {
            delta -= 8;
        }
        let count = self.launcher_item_count();
        let file_list =
            matches!(self.plan, QueryPlan::Files(_)) && !(qs && self.query.trim().is_empty());
        if delta != 0 && count > 0 {
            let next = (self.selected as isize + delta).clamp(0, count as isize - 1) as usize;
            self.selected = next;
            if file_list {
                self.scroll_to_selected = true;
            }
        }

        // ---- Open the action menu ----
        let can_actions = !qs
            && matches!(self.plan, QueryPlan::Files(_))
            && !self.results.is_empty()
            && self.selected < self.results.len();
        let cursor_at_end = egui::text_edit::TextEditState::load(ctx, search_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| r.primary.index.0 >= self.query.chars().count())
            .unwrap_or(false);
        let open_actions = ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Tab)
                || i.consume_key(Modifiers::CTRL, Key::O)
                || i.consume_key(Modifiers::COMMAND, Key::O)
                || (cursor_at_end && i.consume_key(Modifiers::NONE, Key::ArrowRight))
        });
        if open_actions && can_actions {
            self.open_action_menu(self.selected, lang);
            ctx.memory_mut(|m| m.surrender_focus(search_id));
            return;
        }

        // ---- Open containing folder: Ctrl+Enter (Listary) or Cmd+Enter (macOS) ----
        let open_parent = ctx.input_mut(|i| {
            i.consume_key(Modifiers::COMMAND, Key::Enter)
                || i.consume_key(Modifiers::CTRL, Key::Enter)
        });
        if open_parent {
            self.open_containing_folder(ctx);
            return;
        }

        // ---- Activate ----
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        if enter {
            self.activate_selected(ctx);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Top-level launcher frame
    // -----------------------------------------------------------------------------------------

    pub(super) fn launcher_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let lang = self.lang();
        let qs_mode = self.mode == Mode::QuickSwitch;
        let full = ui.max_rect();

        ui.painter()
            .rect_filled(full, CornerRadius::same(18), theme::BG);
        ui.painter().rect_stroke(
            full,
            CornerRadius::same(18),
            Stroke::new(1.0, Color32::from_rgb(43, 48, 62)),
            egui::StrokeKind::Inside,
        );

        self.handle_launcher_keys(&ctx, lang, qs_mode);
        if !self.shown {
            return;
        }

        let top = full.top();
        let left = full.left();
        let right = full.right();
        let menu_open = self.action_menu.is_some();

        // ---- Search bar ----
        let search_rect = Rect::from_min_size(pos2(left, top), vec2(full.width(), SEARCH_H));
        let hint = if qs_mode {
            tr(lang, "Search folders to jump to…", "搜索要跳转的文件夹…")
        } else {
            tr(
                lang,
                "Search files, apps, commands…",
                "搜索文件、应用或命令…",
            )
        };
        let pill: Option<(String, Color32, Color32, Color32)> = if qs_mode {
            Some((
                tr(lang, "Quick Switch", "快速切换").to_string(),
                theme::WARN,
                bg_alpha(theme::WARN, 28),
                bg_alpha(theme::WARN, 90),
            ))
        } else {
            match &self.plan {
                QueryPlan::Web(w) => Some((
                    w.title(lang).to_string(),
                    theme::ACCENT_TEXT,
                    theme::ACCENT_SOFT,
                    theme::ACCENT,
                )),
                QueryPlan::Command(c) => {
                    let title = match &c.source {
                        CommandSource::Builtin(b) => b.title(lang).to_string(),
                        CommandSource::Custom(i) => self
                            .config
                            .commands
                            .get(*i)
                            .map(|x| x.title(lang).to_string())
                            .unwrap_or_else(|| tr(lang, "Command", "命令").to_string()),
                    };
                    Some((
                        title,
                        Color32::from_rgb(150, 232, 214),
                        Color32::from_rgb(26, 60, 58),
                        Color32::from_rgb(58, 160, 150),
                    ))
                }
                _ => None,
            }
        };
        let query_for_menu = self.query.clone();
        let mut query_changed = false;
        let want_focus = self.focus_search;
        let search_id = Id::unique("listary_search");
        {
            let query_ref = &mut self.query;
            let pill_ref = &pill;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(search_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.add_space(20.0);
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    paint_magnifier(
                        ui.painter(),
                        icon_rect,
                        if qs_mode {
                            theme::WARN
                        } else {
                            theme::TEXT_DIM
                        },
                        2.0,
                    );
                    ui.add_space(2.0);
                    if menu_open {
                        let title = if query_for_menu.trim().is_empty() {
                            tr(lang, "Actions", "操作").to_string()
                        } else {
                            query_for_menu.clone()
                        };
                        ui.label(RichText::new(title).size(21.0).color(theme::TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(16.0);
                            paint_pill(
                                ui,
                                tr(lang, "Actions", "动作"),
                                theme::ACCENT_TEXT,
                                theme::ACCENT_SOFT,
                                theme::ACCENT,
                            );
                        });
                    } else {
                        let avail = ui.available_width();
                        let reserve = 130.0;
                        let edit = TextEdit::singleline(query_ref)
                            .id(search_id)
                            .frame(egui::Frame::NONE)
                            .font(FontId::proportional(21.0))
                            .text_color(theme::TEXT)
                            .hint_text(RichText::new(hint).size(21.0).color(theme::TEXT_MUTED))
                            .desired_width((avail - reserve).max(120.0))
                            .margin(Margin::symmetric(4, 8));
                        let resp = ui.add(edit);
                        if want_focus {
                            resp.request_focus();
                        }
                        if resp.changed() {
                            query_changed = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(16.0);
                            if let Some((text, fg, bg, border)) = pill_ref {
                                paint_pill(ui, text, *fg, *bg, *border);
                            } else {
                                ui.label(RichText::new("esc").size(11.5).color(theme::TEXT_MUTED));
                            }
                        });
                    }
                },
            );
        }
        if want_focus {
            self.focus_search = false;
        }
        if query_changed {
            self.on_query_changed(&ctx);
        }

        // ---- Filter chips row ----
        let chips_y = top + SEARCH_H;
        if qs_mode {
            let rect = Rect::from_min_size(
                pos2(left + 20.0, chips_y),
                vec2(full.width() - 40.0, CHIPS_H),
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    let c = pos2(rect.left() + 4.0, rect.center().y);
                    ui.painter().circle_filled(c, 4.0, theme::WARN);
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Pick a folder — it will open in the active file dialog",
                            "选择一个文件夹 — 它会立即跳转到当前文件对话框",
                        ))
                        .size(12.5)
                        .color(theme::TEXT_DIM),
                    );
                },
            );
        } else {
            let filters = self.config.filters.clone();
            let active_filters: Vec<String> = match &self.plan {
                QueryPlan::Files(fq) => fq.filters.clone(),
                _ => Vec::new(),
            };
            let mut toggled: Option<String> = None;
            let chips_rect = Rect::from_min_size(
                pos2(left + 16.0, chips_y + 4.0),
                vec2((full.width() - 154.0).max(100.0), CHIPS_H - 8.0),
            );
            {
                let active_ref = &active_filters;
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(chips_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ScrollArea::horizontal()
                            .id_salt("filter_chips")
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.horizontal_centered(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for f in &filters {
                                        if !f.enabled || f.keyword.is_empty() {
                                            continue;
                                        }
                                        let active = active_ref.iter().any(|k| k == &f.keyword);
                                        let btn = Button::new(
                                            RichText::new(f.display_name(lang)).size(12.5).color(
                                                if active {
                                                    Color32::WHITE
                                                } else {
                                                    theme::TEXT_DIM
                                                },
                                            ),
                                        )
                                        .fill(if active {
                                            theme::ACCENT_SOFT
                                        } else {
                                            theme::BG_BAR
                                        })
                                        .stroke(Stroke::new(
                                            1.0,
                                            if active {
                                                theme::ACCENT
                                            } else {
                                                theme::BORDER_SOFT
                                            },
                                        ))
                                        .corner_radius(13)
                                        .min_size(vec2(0.0, 27.0));
                                        if ui.add(btn).clicked() {
                                            toggled = Some(f.keyword.clone());
                                        }
                                    }
                                });
                            });
                    },
                );
            }
            if let Some(kw) = toggled {
                let add = !active_filters.iter().any(|k| k == &kw);
                self.query = toggle_filter_token(&self.query, &kw, add);
                self.on_query_changed(&ctx);
            }

            let preview_rect = Rect::from_min_size(
                pos2(right - 134.0, chips_y + 4.0),
                vec2(118.0, CHIPS_H - 8.0),
            );
            let allowed = matches!(self.plan, QueryPlan::Files(_));
            let preview_open = self.preview_open;
            let mut preview_clicked = false;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(preview_rect)
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| {
                    let label = format!("{}  ⌥P", tr(lang, "Preview", "预览"));
                    let btn = Button::new(RichText::new(label).size(12.0).color(if preview_open {
                        theme::ACCENT_TEXT
                    } else if allowed {
                        theme::TEXT_DIM
                    } else {
                        theme::TEXT_MUTED
                    }))
                    .fill(if preview_open {
                        theme::ACCENT_SOFT
                    } else {
                        theme::BG_INPUT
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if preview_open {
                            theme::ACCENT
                        } else {
                            theme::BORDER_SOFT
                        },
                    ))
                    .corner_radius(13)
                    .min_size(vec2(0.0, 27.0));
                    if ui.add_enabled(allowed, btn).clicked() {
                        preview_clicked = true;
                    }
                },
            );
            if preview_clicked {
                self.toggle_preview(&ctx);
            }
        }

        // Separators around the content area.
        let sep_y = top + SEARCH_H + CHIPS_H;
        ui.painter().line_segment(
            [pos2(left, sep_y), pos2(right, sep_y)],
            Stroke::new(1.0, theme::BORDER_SOFT),
        );

        let footer_rect = Rect::from_min_max(pos2(left, full.bottom() - FOOTER_H), full.max);
        let content_rect =
            Rect::from_min_max(pos2(left, sep_y + 1.0), pos2(right, footer_rect.top()));

        if self.action_menu.is_some() {
            self.render_action_menu(ui, content_rect, lang);
        } else if qs_mode && self.query.trim().is_empty() {
            self.render_quick_access(ui, content_rect, lang, true);
        } else {
            match self.plan.clone() {
                QueryPlan::Idle => self.render_quick_access(ui, content_rect, lang, false),
                QueryPlan::Web(w) => self.render_web_card(ui, content_rect, lang, &w),
                QueryPlan::Command(c) => self.render_command_card(ui, content_rect, lang, &c),
                QueryPlan::Files(_) => self.render_files_area(ui, content_rect, lang),
            }
        }

        // ---- Footer ----
        let p = ui.painter();
        let footer_rr = CornerRadius {
            nw: 0,
            ne: 0,
            sw: 18,
            se: 18,
        };
        p.rect_filled(footer_rect, footer_rr, theme::BG_BAR);
        p.line_segment(
            [
                pos2(footer_rect.left(), footer_rect.top()),
                pos2(footer_rect.right(), footer_rect.top()),
            ],
            Stroke::new(1.0, theme::BORDER_SOFT),
        );
        let cy = footer_rect.center().y;
        let dot_color = if self.scanning {
            theme::ACCENT
        } else if self.last_scan_errors > 0 {
            theme::WARN
        } else {
            theme::SUCCESS
        };
        p.circle_filled(pos2(footer_rect.left() + 20.0, cy), 3.5, dot_color);
        let total = self.index.shared.count();
        let status = if self.scanning {
            format!(
                "{} {} …",
                tr(lang, "Indexing", "正在建立索引"),
                format_count(self.scan_count.max(total))
            )
        } else {
            format!(
                "{} {}",
                format_count(total),
                tr(lang, "items indexed", "个项目已索引")
            )
        };
        let s_rect = p.text(
            pos2(footer_rect.left() + 30.0, cy),
            Align2::LEFT_CENTER,
            status,
            FontId::proportional(11.5),
            theme::TEXT_MUTED,
        );
        let mut info = String::new();
        if qs_mode {
            if let Some(app) = &self.last_external_app
                && !app.name.is_empty()
            {
                info = format!("· {}", app.name);
            }
        } else if !self.searching {
            if let Some(ms) = self.last_search_ms {
                info = format!("· {:.1} ms", ms);
            }
        } else {
            info = "· …".into();
        }
        if !info.is_empty() {
            p.text(
                pos2(s_rect.right() + 10.0, cy),
                Align2::LEFT_CENTER,
                info,
                FontId::proportional(11.5),
                theme::TEXT_MUTED,
            );
        }

        let hints = if self.action_menu.is_some() {
            tr(
                lang,
                "↑↓ Select   ↵ Run   esc Back",
                "↑↓ 选择   ↵ 执行   esc 返回",
            )
        } else if qs_mode {
            tr(
                lang,
                "↑↓ Select   ↵ Jump   esc Cancel",
                "↑↓ 选择   ↵ 跳转   esc 取消",
            )
        } else {
            tr(
                lang,
                "↑↓ Navigate   ↵ Open   ⌘↵ Folder   ⌥P Preview   ⌃O Actions   esc Close",
                "↑↓ 选择   ↵ 打开   ⌘↵ 所在文件夹   ⌥P 预览   ⌃O 动作   esc 关闭",
            )
        };
        p.text(
            pos2(footer_rect.right() - 16.0, cy),
            Align2::RIGHT_CENTER,
            hints,
            FontId::proportional(11.0),
            theme::TEXT_MUTED,
        );

        // Keep the search field focused unless the action menu is open.
        if self.action_menu.is_none() && !ctx.memory(|m| m.has_focus(search_id)) {
            ctx.memory_mut(|m| m.request_focus(search_id));
        }
    }

    // -----------------------------------------------------------------------------------------
    // Files results
    // -----------------------------------------------------------------------------------------

    fn render_files_area(&mut self, ui: &mut Ui, rect: Rect, lang: Lang) {
        let selected_hit = self.results.get(self.selected).cloned();
        if self.preview_open && selected_hit.is_some() {
            let preview_w = 330.0;
            let list_rect =
                Rect::from_min_max(rect.min, pos2(rect.right() - preview_w - 16.0, rect.max.y));
            let prev_rect = Rect::from_min_max(
                pos2(rect.right() - preview_w, rect.top() + 8.0),
                pos2(rect.right() - 12.0, rect.bottom() - 8.0),
            );
            ui.painter().line_segment(
                [
                    pos2(prev_rect.left() - 8.0, rect.top() + 14.0),
                    pos2(prev_rect.left() - 8.0, rect.bottom() - 14.0),
                ],
                Stroke::new(1.0, theme::BORDER_SOFT),
            );
            self.render_results(ui, list_rect, lang);
            if let Some(hit) = selected_hit {
                self.render_preview(ui, prev_rect, lang, &hit);
            }
        } else {
            self.render_results(ui, rect, lang);
        }
    }

    fn render_results(&mut self, ui: &mut Ui, rect: Rect, lang: Lang) {
        let ctx = ui.ctx().clone();
        if self.results.is_empty() {
            self.render_empty_results(ui, rect, lang);
            return;
        }
        let count = self.results.len();
        if self.selected >= count {
            self.selected = count - 1;
        }
        let home = self.home.clone();
        let mut new_selected: Option<usize> = None;
        let mut activate_idx: Option<usize> = None;
        let mut action_idx: Option<usize> = None;
        let pointer_moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        let scroll_to_selected = self.scroll_to_selected;
        let selected_start = self.selected;
        let results = &self.results;

        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.add_space(4.0);
                ScrollArea::vertical()
                    .id_salt("results_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width();
                        for (i, hit) in results.iter().enumerate().take(count) {
                            let (row_rect, resp) =
                                ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
                            let selected_now = i == selected_start;
                            let hovered = resp.hovered() && !selected_now;
                            let category = Category::of_entry(&hit.entry);
                            let name_w = (width - 58.0 - 246.0 - 26.0).max(90.0);
                            let name_job = highlighted_name_job(
                                hit.entry.name(),
                                &hit.highlights,
                                15.5,
                                name_w,
                            );
                            let subtitle = friendly_path_str(hit.entry.parent(), &home);
                            let (meta1, meta2) = row_meta(&hit.entry, lang);
                            paint_row(
                                ui,
                                row_rect,
                                selected_now,
                                hovered,
                                category,
                                name_job,
                                &subtitle,
                                &meta1,
                                &meta2,
                                false,
                            );
                            if resp.hovered() && pointer_moved {
                                new_selected = Some(i);
                            }
                            if resp.clicked() {
                                new_selected = Some(i);
                            }
                            if resp.double_clicked() {
                                new_selected = Some(i);
                                activate_idx = Some(i);
                            }
                            if resp.secondary_clicked() {
                                new_selected = Some(i);
                                action_idx = Some(i);
                            }
                            if selected_now && scroll_to_selected {
                                ui.scroll_to_rect(row_rect, Some(Align::Center));
                            }
                        }
                        ui.add_space(6.0);
                    });
            },
        );
        self.scroll_to_selected = false;
        if let Some(i) = new_selected {
            self.selected = i;
        }
        if let Some(i) = action_idx {
            self.selected = i;
            self.open_action_menu(i, lang);
        } else if let Some(i) = activate_idx
            && let Some(hit) = self.results.get(i).cloned()
        {
            self.open_hit(&ctx, &hit, lang);
        }
    }

    fn render_empty_results(&mut self, ui: &mut Ui, rect: Rect, lang: Lang) {
        let searching = self.searching;
        let scanning = self.scanning;
        let scan_count = self.scan_count;
        let index_empty = self.index.shared.count() == 0;
        let raw = self.query.trim().to_string();
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.add_space((rect.height() * 0.20).max(24.0));
                if searching {
                    ui.add(egui::Spinner::new().size(30.0).color(theme::ACCENT));
                } else {
                    let (ir, _) = ui.allocate_exact_size(vec2(58.0, 58.0), Sense::hover());
                    paint_magnifier(ui.painter(), ir, theme::TEXT_MUTED, 2.6);
                }
                ui.add_space(14.0);
                let title = if raw.is_empty() {
                    tr(lang, "Start typing to search", "输入关键词开始搜索").to_string()
                } else {
                    format!("{} “{}”", tr(lang, "No results for", "未找到匹配"), raw)
                };
                ui.label(RichText::new(title).size(18.0).color(theme::TEXT));
                ui.add_space(8.0);
                let desc = if searching {
                    tr(lang, "Searching…", "正在搜索…").to_string()
                } else if scanning {
                    format!(
                        "{} {}",
                        tr(
                            lang,
                            "The index is still being built — scanned",
                            "索引仍在建立中 — 已扫描"
                        ),
                        format_count(scan_count)
                    )
                } else if index_empty {
                    tr(
                        lang,
                        "The index is empty. Open Settings → Index to add folders.",
                        "索引为空。请打开 设置 → 索引 添加文件夹。",
                    )
                    .to_string()
                } else {
                    tr(
                        lang,
                        "Try fewer keywords, a filter like doc: or folder:, or check the spelling.",
                        "试试更少的关键词、过滤器（doc:、folder:），或检查拼写。",
                    )
                    .to_string()
                };
                ui.label(RichText::new(desc).size(13.0).color(theme::TEXT_DIM));
            },
        );
    }

    // -----------------------------------------------------------------------------------------
    // Quick Access / welcome screen
    // -----------------------------------------------------------------------------------------

    fn render_quick_access(&mut self, ui: &mut Ui, rect: Rect, lang: Lang, qs_mode: bool) {
        if self.quick_items.is_empty() {
            self.render_welcome(ui, rect, lang, qs_mode);
            return;
        }
        let ctx = ui.ctx().clone();
        let items = self.quick_items.clone();
        let home = self.home.clone();
        let selected_start = self.selected;
        let mut new_selected: Option<usize> = None;
        let mut activate_idx: Option<usize> = None;
        let pointer_moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);

        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("quick_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width();
                        ui.add_space(4.0);
                        let mut last_section: Option<QuickSection> = None;
                        for (i, item) in items.iter().enumerate() {
                            if last_section != Some(item.section) {
                                last_section = Some(item.section);
                                if i > 0 {
                                    ui.add_space(6.0);
                                }
                                let header = match item.section {
                                    QuickSection::Favorites => tr(lang, "FAVORITES", "收藏夹"),
                                    QuickSection::Recent => tr(lang, "RECENT", "最近使用"),
                                    QuickSection::RecentFolders => {
                                        tr(lang, "RECENT FOLDERS", "最近使用的文件夹")
                                    }
                                };
                                ui.horizontal(|ui| {
                                    ui.add_space(18.0);
                                    ui.label(
                                        RichText::new(header)
                                            .size(11.0)
                                            .color(theme::TEXT_MUTED)
                                            .strong(),
                                    );
                                });
                                ui.add_space(2.0);
                            }
                            let (row_rect, resp) =
                                ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
                            let selected_now = i == selected_start;
                            let hovered = resp.hovered() && !selected_now;
                            let category = item.category;
                            let name_job = highlighted_name_job(
                                &item.name,
                                &[],
                                15.0,
                                (width - 58.0 - 240.0).max(90.0),
                            );
                            let subtitle = friendly_path_str(&item.path, &home);
                            let meta = match item.kind {
                                EntryKind::Dir => tr(lang, "Folder", "文件夹"),
                                EntryKind::App => tr(lang, "Application", "应用程序"),
                                EntryKind::File => tr(lang, "File", "文件"),
                            };
                            paint_row(
                                ui,
                                row_rect,
                                selected_now,
                                hovered,
                                category,
                                name_job,
                                &subtitle,
                                "",
                                meta,
                                false,
                            );
                            if resp.hovered() && pointer_moved {
                                new_selected = Some(i);
                            }
                            if resp.clicked() {
                                new_selected = Some(i);
                            }
                            if resp.double_clicked() {
                                new_selected = Some(i);
                                activate_idx = Some(i);
                            }
                        }
                        ui.add_space(8.0);
                    });
            },
        );
        if let Some(i) = new_selected {
            self.selected = i;
        }
        if let Some(i) = activate_idx {
            self.selected = i;
            if let Some(item) = items.get(i).cloned() {
                if qs_mode {
                    self.quick_switch_to(&ctx, &item.path);
                } else {
                    self.open_quick_item(&ctx, &item);
                }
            }
        }
    }

    fn render_welcome(&mut self, ui: &mut Ui, rect: Rect, lang: Lang, qs_mode: bool) {
        let hotkey = pretty_hotkey(&self.config.general.search_hotkey);
        let qs_key = pretty_hotkey(&self.config.general.quick_switch_hotkey);
        let ctx = ui.ctx().clone();
        let mut open_settings_clicked = false;

        // Top block (logo, title, tagline), centered.
        let top_h = 148.0_f32;
        let top_rect = Rect::from_min_size(rect.min, vec2(rect.width(), top_h));
        ui.scope_builder(
            UiBuilder::new().max_rect(top_rect).layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.add_space(20.0);
                let (logo_rect, _) = ui.allocate_exact_size(vec2(54.0, 54.0), Sense::hover());
                theme::paint_category_icon_at(ui.painter(), logo_rect, Category::App);
                ui.add_space(6.0);
                ui.label(RichText::new("ListaryMac").size(24.0).color(theme::TEXT));
                ui.add_space(2.0);
                let tagline = if qs_mode {
                    tr(
                        lang,
                        "Quick Switch: type to find a folder, then press Enter to jump your file dialog there.",
                        "快速切换：输入关键词查找文件夹，按 Enter 即可让文件对话框跳转到该文件夹。",
                    )
                } else {
                    tr(
                        lang,
                        "Instant file search, app launcher and command box — inspired by Listary.",
                        "即时文件搜索、应用启动器与命令框 — 灵感来自 Listary。",
                    )
                };
                ui.label(RichText::new(tagline).size(13.0).color(theme::TEXT_DIM));
            },
        );

        let cw = 640.0_f32.min(rect.width() - 48.0);
        let x0 = rect.center().x - cw * 0.5;
        if qs_mode {
            // Quick Switch: permission hint or a short how-to.
            let box_rect = Rect::from_min_size(pos2(x0, top_rect.bottom() + 10.0), vec2(cw, 112.0));
            ui.painter()
                .rect_filled(box_rect, CornerRadius::same(12), theme::BG_BAR);
            ui.painter().rect_stroke(
                box_rect,
                CornerRadius::same(12),
                Stroke::new(
                    1.0,
                    if macos::is_accessibility_trusted() {
                        theme::BORDER_SOFT
                    } else {
                        bg_alpha(theme::WARN, 110)
                    },
                ),
                egui::StrokeKind::Inside,
            );
            let mut open_settings = false;
            let trusted = macos::is_accessibility_trusted();
            ui.scope_builder(
                UiBuilder::new().max_rect(box_rect.shrink2(vec2(18.0, 14.0))).layout(Layout::top_down(Align::Min)),
                |ui| {
                    if trusted {
                        ui.label(
                            RichText::new(format!("{}  {}", tr(lang, "Trigger", "快捷键"), qs_key))
                                .size(14.0)
                                .color(theme::ACCENT_TEXT)
                                .strong(),
                        );
                        ui.add_space(4.0);
                        ui.add(
                            Label::new(
                                RichText::new(tr(
                                    lang,
                                    "Open or Save a file in any app, press the Quick Switch hotkey, type a folder name and press Enter. Listary types the path into the dialog for you.",
                                    "在任意应用中打开“打开/存储”对话框，按下快速切换热键，输入文件夹名称并回车，Listary 会自动把该路径填入对话框。",
                                ))
                                .size(12.5)
                                .color(theme::TEXT_DIM),
                            )
                            .wrap(),
                        );
                    } else {
                        ui.label(
                            RichText::new(tr(lang, "Accessibility permission required", "需要“辅助功能”权限"))
                                .size(14.0)
                                .color(theme::WARN)
                                .strong(),
                        );
                        ui.add_space(4.0);
                        ui.add(
                            Label::new(
                                RichText::new(tr(
                                    lang,
                                    "Quick Switch sends ⌘⇧G and types the path into the target file dialog. Allow ListaryMac in System Settings → Privacy & Security → Accessibility, then restart it.",
                                    "快速切换需要模拟 ⌘⇧G 并输入路径。请在 系统设置 → 隐私与安全性 → 辅助功能 中允许 ListaryMac，然后重新启动。",
                                ))
                                .size(12.5)
                                .color(Color32::from_rgb(255, 222, 160)),
                            )
                            .wrap(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button(tr(lang, "Open System Settings", "打开系统设置")).clicked() {
                                macos::open_accessibility_settings();
                            }
                            if ui.button(tr(lang, "Settings…", "设置…")).clicked() {
                                open_settings = true;
                            }
                        });
                    }
                },
            );
            if open_settings {
                self.open_settings(&ctx);
            }
            return;
        }

        // Two-column tip cards laid out manually so they stay neatly inside the window.
        let tips: [(&str, &str, &str); 4] = [
            (
                "folder: report",
                tr(lang, "Folders only", "只搜索文件夹"),
                tr(
                    lang,
                    "q: filter · add doc:, pic: …",
                    "在关键词后加过滤器，如 doc:、pic:",
                ),
            ),
            (
                "doc: invoice",
                tr(lang, "Documents only", "只搜索文档"),
                tr(
                    lang,
                    "PDF · Word · Excel · Pages…",
                    "PDF、Word、Excel、Pages…",
                ),
            ),
            (
                "g rust async",
                tr(lang, "Web search", "网页搜索"),
                tr(
                    lang,
                    "g · wiki · b · github · bilibili",
                    "g、wiki、b、github、bilibili",
                ),
            ),
            (
                "opt  /  terminal",
                tr(lang, "Commands", "命令"),
                tr(
                    lang,
                    "Settings · Terminal · mkdir · touch",
                    "设置、终端、mkdir、touch",
                ),
            ),
        ];
        let gap = 12.0;
        let card_w = (cw - gap) * 0.5;
        let card_h = 62.0;
        let cards_top = top_rect.bottom() + 2.0;
        let mut card_i = 0usize;
        for row in 0..2 {
            for col in 0..2 {
                let (example, title, desc) = tips[card_i];
                card_i += 1;
                let card = Rect::from_min_size(
                    pos2(
                        x0 + col as f32 * (card_w + gap),
                        cards_top + row as f32 * (card_h + gap),
                    ),
                    vec2(card_w, card_h),
                );
                ui.painter()
                    .rect_filled(card, CornerRadius::same(12), theme::BG_BAR);
                ui.painter().rect_stroke(
                    card,
                    CornerRadius::same(12),
                    Stroke::new(1.0, theme::BORDER_SOFT),
                    egui::StrokeKind::Inside,
                );
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(card.shrink2(vec2(14.0, 8.0)))
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        ui.label(RichText::new(title).size(12.5).color(theme::TEXT));
                        ui.label(
                            RichText::new(example)
                                .size(12.5)
                                .color(theme::ACCENT_TEXT)
                                .monospace(),
                        );
                        paint_elided(
                            ui.painter(),
                            pos2(card.left() + 14.0, card.bottom() - 12.0),
                            Align2::LEFT_CENTER,
                            desc,
                            FontId::proportional(11.0),
                            theme::TEXT_MUTED,
                            card.width() - 28.0,
                        );
                    },
                );
            }
        }
        let bottom_y = cards_top + 2.0 * (card_h + gap) + 4.0;
        ui.painter().text(
            pos2(rect.center().x, bottom_y + 12.0),
            Align2::CENTER_CENTER,
            format!(
                "{}  {}   ·   {}  {}",
                tr(lang, "Open anywhere", "随时呼出"),
                hotkey,
                tr(lang, "Quick Switch", "快速切换"),
                qs_key
            ),
            FontId::proportional(12.0),
            theme::TEXT_MUTED,
        );
        let btn_rect = Rect::from_min_size(
            pos2(rect.center().x - 52.0, bottom_y + 28.0),
            vec2(104.0, 28.0),
        );
        if btn_rect.bottom() <= rect.bottom() {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(btn_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    if secondary_small_button(ui, tr(lang, "Open Settings", "打开设置")).clicked()
                    {
                        open_settings_clicked = true;
                    }
                },
            );
        }
        if open_settings_clicked {
            self.open_settings(&ctx);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Web / command plan cards
    // -----------------------------------------------------------------------------------------

    fn render_web_card(&mut self, ui: &mut Ui, rect: Rect, lang: Lang, w: &WebPlan) {
        let ctx = ui.ctx().clone();
        let card = Rect::from_min_max(
            pos2(rect.left() + 18.0, rect.top() + 18.0),
            pos2(
                rect.right() - 18.0,
                (rect.top() + 224.0).min(rect.bottom() - 18.0),
            ),
        );
        let p = ui.painter();
        p.rect_filled(card, CornerRadius::same(14), theme::BG_BAR);
        p.rect_stroke(
            card,
            CornerRadius::same(14),
            Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Inside,
        );

        let has_placeholder = w.url_template.contains("{query}");
        let title = if has_placeholder {
            format!("{} {}", tr(lang, "Search", "搜索"), w.title(lang))
        } else {
            format!("{} {}", tr(lang, "Open", "打开"), w.title(lang))
        };
        let icon_c = pos2(card.left() + 52.0, card.top() + 52.0);
        p.circle_filled(icon_c, 25.0, theme::ACCENT_SOFT);
        p.circle_stroke(icon_c, 25.0, Stroke::new(1.5, theme::ACCENT));
        let initial = w
            .title(lang)
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        p.text(
            icon_c,
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(23.0),
            theme::ACCENT_TEXT,
        );
        paint_elided(
            p,
            pos2(card.left() + 92.0, card.top() + 38.0),
            Align2::LEFT_CENTER,
            &title,
            FontId::proportional(20.0),
            theme::TEXT,
            card.width() - 120.0,
        );
        let query_line = if w.query.is_empty() {
            tr(
                lang,
                "Type your query after the keyword…",
                "在关键词后输入搜索内容…",
            )
            .to_string()
        } else {
            w.query.clone()
        };
        paint_elided(
            p,
            pos2(card.left() + 92.0, card.top() + 69.0),
            Align2::LEFT_CENTER,
            &query_line,
            FontId::proportional(15.0),
            if w.query.is_empty() {
                theme::TEXT_MUTED
            } else {
                theme::ACCENT_TEXT
            },
            card.width() - 120.0,
        );
        p.line_segment(
            [
                pos2(card.left() + 24.0, card.bottom() - 74.0),
                pos2(card.right() - 24.0, card.bottom() - 74.0),
            ],
            Stroke::new(1.0, theme::BORDER_SOFT),
        );
        paint_elided(
            p,
            pos2(card.left() + 26.0, card.bottom() - 52.0),
            Align2::LEFT_CENTER,
            &format!("{}  {}", tr(lang, "URL", "网址"), w.url),
            FontId::proportional(12.0),
            theme::TEXT_DIM,
            card.width() - 52.0,
        );
        p.text(
            pos2(card.left() + 26.0, card.bottom() - 24.0),
            Align2::LEFT_CENTER,
            tr(
                lang,
                "Press ↵ or click to open in your default browser",
                "按 ↵ 或点击即可在默认浏览器中打开",
            ),
            FontId::proportional(12.5),
            theme::TEXT_MUTED,
        );

        let resp = ui.interact(card, Id::unique("web_card"), Sense::click());
        if resp.hovered() {
            ui.painter().rect_stroke(
                card,
                CornerRadius::same(14),
                Stroke::new(1.0, theme::ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if resp.clicked() {
            self.activate_web(&ctx, w);
        }
    }

    fn render_command_card(&mut self, ui: &mut Ui, rect: Rect, lang: Lang, c: &CommandPlan) {
        let ctx = ui.ctx().clone();
        let card = Rect::from_min_max(
            pos2(rect.left() + 18.0, rect.top() + 18.0),
            pos2(
                rect.right() - 18.0,
                (rect.top() + 224.0).min(rect.bottom() - 18.0),
            ),
        );
        let (title, desc, program_line, is_options) = match &c.source {
            CommandSource::Builtin(b) => (
                b.title(lang).to_string(),
                b.description(lang).to_string(),
                format!("{} {}", c.keyword, c.query).trim().to_string(),
                *b == BuiltinCommand::Options,
            ),
            CommandSource::Custom(i) => {
                let cfg = self.config.commands.get(*i);
                let title = cfg
                    .map(|x| x.title(lang).to_string())
                    .unwrap_or_else(|| c.keyword.clone());
                let desc = cfg
                    .map(|x| format!("{} {}", x.program, x.args))
                    .unwrap_or_default();
                let line = format!("{} {}", c.keyword, c.query).trim().to_string();
                (title, desc, line, false)
            }
        };
        let p = ui.painter();
        p.rect_filled(card, CornerRadius::same(14), theme::BG_BAR);
        p.rect_stroke(
            card,
            CornerRadius::same(14),
            Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Inside,
        );

        let icon_c = pos2(card.left() + 54.0, card.top() + 54.0);
        let icon_rect = Rect::from_center_size(icon_c, vec2(42.0, 42.0));
        theme::paint_category_icon_at(p, icon_rect, Category::Code);

        paint_elided(
            p,
            pos2(card.left() + 92.0, card.top() + 38.0),
            Align2::LEFT_CENTER,
            &title,
            FontId::proportional(20.0),
            theme::TEXT,
            card.width() - 120.0,
        );
        paint_elided(
            p,
            pos2(card.left() + 92.0, card.top() + 68.0),
            Align2::LEFT_CENTER,
            &desc,
            FontId::proportional(13.0),
            theme::TEXT_DIM,
            card.width() - 120.0,
        );
        p.line_segment(
            [
                pos2(card.left() + 24.0, card.bottom() - 78.0),
                pos2(card.right() - 24.0, card.bottom() - 78.0),
            ],
            Stroke::new(1.0, theme::BORDER_SOFT),
        );
        paint_elided(
            p,
            pos2(card.left() + 26.0, card.bottom() - 55.0),
            Align2::LEFT_CENTER,
            &if program_line.is_empty() {
                c.keyword.clone()
            } else {
                program_line
            },
            FontId::monospace(13.5),
            theme::ACCENT_TEXT,
            card.width() - 52.0,
        );
        let hint = if is_options {
            tr(
                lang,
                "Press ↵ to open ListaryMac Settings",
                "按 ↵ 打开 ListaryMac 设置",
            )
        } else {
            tr(lang, "Press ↵ to run this command", "按 ↵ 运行此命令")
        };
        p.text(
            pos2(card.left() + 26.0, card.bottom() - 25.0),
            Align2::LEFT_CENTER,
            hint,
            FontId::proportional(12.5),
            theme::TEXT_MUTED,
        );

        let resp = ui.interact(card, Id::unique("command_card"), Sense::click());
        if resp.hovered() {
            ui.painter().rect_stroke(
                card,
                CornerRadius::same(14),
                Stroke::new(1.0, Color32::from_rgb(58, 160, 150)),
                egui::StrokeKind::Inside,
            );
        }
        if resp.clicked() {
            self.activate_command(&ctx, c, lang);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Action menu
    // -----------------------------------------------------------------------------------------

    fn render_action_menu(&mut self, ui: &mut Ui, rect: Rect, lang: Lang) {
        let Some(menu) = self.action_menu.clone() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let entry = menu.entry.clone();
        let actions = menu.actions.clone();
        let selected_start = menu.selected;
        let pointer_moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        let mut new_selected: Option<usize> = None;
        let mut run_idx: Option<usize> = None;

        // Header showing the target item.
        let header_rect = Rect::from_min_size(rect.min, vec2(rect.width(), 58.0));
        ui.painter().line_segment(
            [
                pos2(rect.left(), header_rect.bottom()),
                pos2(rect.right(), header_rect.bottom()),
            ],
            Stroke::new(1.0, theme::BORDER_SOFT),
        );
        let icon_rect = Rect::from_center_size(
            pos2(rect.left() + 38.0, header_rect.center().y),
            vec2(32.0, 32.0),
        );
        theme::paint_category_icon_at(ui.painter(), icon_rect, Category::of_entry(&entry));
        paint_elided(
            ui.painter(),
            pos2(rect.left() + 64.0, header_rect.center().y - 9.0),
            Align2::LEFT_CENTER,
            entry.name(),
            FontId::proportional(15.0),
            theme::TEXT,
            rect.width() - 90.0,
        );
        let parent = friendly_path_str(entry.parent(), &self.home);
        paint_elided(
            ui.painter(),
            pos2(rect.left() + 64.0, header_rect.center().y + 10.0),
            Align2::LEFT_CENTER,
            &parent,
            FontId::proportional(11.5),
            theme::TEXT_MUTED,
            rect.width() - 90.0,
        );

        let list_rect = Rect::from_min_max(pos2(rect.left(), header_rect.bottom()), rect.max);
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(list_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("actions_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width();
                        ui.add_space(4.0);
                        for (i, action) in actions.iter().enumerate() {
                            if action.separator_before {
                                ui.add_space(2.0);
                                let (sep, _) =
                                    ui.allocate_exact_size(vec2(width - 28.0, 7.0), Sense::hover());
                                ui.painter().line_segment(
                                    [
                                        pos2(sep.left() + 14.0, sep.center().y),
                                        pos2(sep.right() - 6.0, sep.center().y),
                                    ],
                                    Stroke::new(1.0, theme::BORDER_SOFT),
                                );
                            }
                            let (row_rect, resp) =
                                ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
                            let row = row_rect.shrink2(vec2(8.0, 2.0));
                            let selected_now = i == selected_start;
                            let hovered = resp.hovered() && !selected_now;
                            let bg = selection_fill(selected_now, hovered, action.danger);
                            if bg != Color32::TRANSPARENT {
                                ui.painter().rect_filled(row, CornerRadius::same(9), bg);
                            }
                            if selected_now {
                                let bar = Rect::from_min_size(
                                    pos2(row.left() + 2.0, row.top() + 8.0),
                                    vec2(3.0, row.height() - 16.0),
                                );
                                ui.painter().rect_filled(
                                    bar,
                                    CornerRadius::same(2),
                                    if action.danger {
                                        theme::DANGER
                                    } else {
                                        theme::ACCENT
                                    },
                                );
                            }
                            let dot = pos2(row.left() + 22.0, row.center().y);
                            let dot_col = if action.danger {
                                theme::DANGER
                            } else if selected_now {
                                theme::ACCENT
                            } else {
                                theme::TEXT_MUTED
                            };
                            ui.painter().circle_filled(dot, 3.0, dot_col);
                            let text_col = if action.danger {
                                Color32::from_rgb(255, 156, 156)
                            } else {
                                theme::TEXT
                            };
                            paint_elided(
                                ui.painter(),
                                pos2(row.left() + 38.0, row.center().y),
                                Align2::LEFT_CENTER,
                                &action.title,
                                FontId::proportional(14.5),
                                text_col,
                                row.width() - 120.0,
                            );
                            if !action.hint.is_empty() {
                                ui.painter().text(
                                    pos2(row.right() - 14.0, row.center().y),
                                    Align2::RIGHT_CENTER,
                                    &action.hint,
                                    FontId::proportional(11.5),
                                    theme::TEXT_MUTED,
                                );
                            }
                            if resp.hovered() && pointer_moved {
                                new_selected = Some(i);
                            }
                            if resp.double_clicked() {
                                new_selected = Some(i);
                                run_idx = Some(i);
                            } else if resp.clicked() {
                                if selected_now {
                                    run_idx = Some(i);
                                } else {
                                    new_selected = Some(i);
                                }
                            }
                        }
                        ui.add_space(8.0);
                    });
            },
        );

        if let Some(i) = new_selected
            && let Some(m) = self.action_menu.as_mut()
        {
            m.selected = i;
        }
        if let Some(i) = run_idx
            && let Some(action) = actions.get(i)
        {
            let cmd = action.cmd.clone();
            self.action_menu = None;
            self.execute_action(&ctx, cmd, &entry, lang);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Preview pane
    // -----------------------------------------------------------------------------------------

    fn prepare_preview(&mut self, ctx: &egui::Context, entry: &FileEntry) {
        let key = format!("{}:{}", entry.path, entry.mtime);
        if self.preview_key == key {
            return;
        }
        self.preview_key = key;
        self.preview_tex = None;
        self.preview_tex_size = Vec2::ZERO;
        self.preview_text = None;
        self.preview_failed = false;
        self.preview_dir_count = None;

        let path = Path::new(entry.path.as_ref());
        let cat = Category::of_entry(entry);

        match cat {
            Category::Image => {
                let small_enough = std::fs::metadata(path)
                    .map(|m| m.len() <= 80 * 1024 * 1024)
                    .unwrap_or(false);
                if small_enough {
                    match image::open(path) {
                        Ok(img) => {
                            let thumb = img.thumbnail(720, 480).to_rgba8();
                            let (w, h) = thumb.dimensions();
                            let color = egui::ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                thumb.as_raw(),
                            );
                            let tex = ctx.load_texture(
                                format!("listary_preview:{}", entry.path),
                                color,
                                TextureOptions::LINEAR,
                            );
                            self.preview_tex_size = vec2(w as f32, h as f32);
                            self.preview_tex = Some(tex);
                        }
                        Err(_) => {
                            self.preview_failed = true;
                            if entry.ext == "svg" || entry.ext == "heic" || entry.ext == "heif" {
                                self.preview_text = read_text_preview(path);
                            }
                        }
                    }
                } else {
                    self.preview_failed = true;
                }
            }
            Category::Folder => {
                self.preview_dir_count =
                    std::fs::read_dir(path).ok().map(|rd| rd.take(5000).count());
            }
            Category::Document
            | Category::Code
            | Category::Other
            | Category::Archive
            | Category::Audio
            | Category::Video
            | Category::App => {
                let text_exts = [
                    "txt",
                    "md",
                    "markdown",
                    "rst",
                    "csv",
                    "tsv",
                    "json",
                    "jsonl",
                    "toml",
                    "yaml",
                    "yml",
                    "xml",
                    "html",
                    "htm",
                    "css",
                    "scss",
                    "less",
                    "js",
                    "mjs",
                    "cjs",
                    "ts",
                    "tsx",
                    "jsx",
                    "rs",
                    "py",
                    "go",
                    "java",
                    "c",
                    "cc",
                    "cpp",
                    "h",
                    "hpp",
                    "swift",
                    "m",
                    "mm",
                    "rb",
                    "php",
                    "cs",
                    "kt",
                    "kts",
                    "sh",
                    "zsh",
                    "bash",
                    "fish",
                    "sql",
                    "lua",
                    "pl",
                    "r",
                    "vue",
                    "svelte",
                    "ini",
                    "cfg",
                    "conf",
                    "log",
                    "rtf",
                    "tex",
                    "org",
                    "gitignore",
                    "env",
                    "dockerfile",
                    "makefile",
                ];
                let text_like = text_exts.contains(&entry.ext.as_str());
                let size_ok = std::fs::metadata(path)
                    .map(|m| m.len() <= 2 * 1024 * 1024)
                    .unwrap_or(false);
                if text_like && size_ok {
                    self.preview_text = read_text_preview(path);
                    if self.preview_text.is_none() {
                        self.preview_failed = true;
                    }
                } else if cat == Category::Other && size_ok {
                    // Unknown extension: show text if it looks like UTF-8 text.
                    self.preview_text = read_text_preview(path);
                }
            }
        }
    }

    fn render_preview(&mut self, ui: &mut Ui, rect: Rect, lang: Lang, hit: &SearchHit) {
        let ctx = ui.ctx().clone();
        let entry = hit.entry.clone();
        self.prepare_preview(&ctx, &entry);

        let inner_w = (rect.width() - 30.0).max(100.0);
        let cat = Category::of_entry(&entry);
        let kind_label = match entry.kind {
            EntryKind::Dir => tr(lang, "Folder", "文件夹").to_string(),
            EntryKind::App => tr(lang, "Application", "应用程序").to_string(),
            EntryKind::File => {
                if entry.ext.is_empty() {
                    tr(lang, "File", "文件").to_string()
                } else {
                    format!("{} {}", entry.ext.to_uppercase(), tr(lang, "File", "文件"))
                }
            }
        };
        let size_label = if entry.kind == EntryKind::File {
            human_size(entry.size)
        } else {
            String::new()
        };
        let subtitle = if size_label.is_empty() {
            kind_label.clone()
        } else {
            format!("{kind_label} · {size_label}")
        };

        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                egui::Frame::NONE
                    .fill(theme::BG_BAR)
                    .stroke(Stroke::new(1.0, theme::BORDER_SOFT))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_width(inner_w);
                        ui.set_max_width(inner_w);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "PREVIEW", "预览"))
                                    .size(10.5)
                                    .color(theme::TEXT_MUTED)
                                    .strong(),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new("⌥P").size(10.5).color(theme::TEXT_MUTED));
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            theme::category_icon(ui, cat, 34.0);
                            ui.add_space(2.0);
                            ui.vertical(|ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(entry.name()).size(15.0).color(theme::TEXT),
                                    )
                                    .wrap(),
                                );
                                ui.label(RichText::new(subtitle).size(11.5).color(theme::TEXT_DIM));
                            });
                        });
                        ui.add_space(10.0);

                        if let Some(tex) = &self.preview_tex {
                            let max_w = inner_w;
                            let max_h = 186.0_f32;
                            let tex_size = self.preview_tex_size;
                            let scale = (max_w / tex_size.x.max(1.0))
                                .min(max_h / tex_size.y.max(1.0))
                                .min(1.0);
                            let draw_size =
                                vec2((tex_size.x * scale).max(1.0), (tex_size.y * scale).max(1.0));
                            let (area, _) =
                                ui.allocate_exact_size(vec2(inner_w, max_h), Sense::hover());
                            let img_rect = Rect::from_center_size(area.center(), draw_size);
                            let backdrop = img_rect.expand(5.0);
                            ui.painter().rect_filled(
                                backdrop,
                                CornerRadius::same(8),
                                theme::BG_INPUT,
                            );
                            ui.painter().rect_stroke(
                                backdrop,
                                CornerRadius::same(8),
                                Stroke::new(1.0, theme::BORDER_SOFT),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().image(
                                tex.id(),
                                img_rect,
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else if let Some(text) = &self.preview_text {
                            let text = text.clone();
                            egui::Frame::NONE
                                .fill(theme::BG_INPUT)
                                .corner_radius(CornerRadius::same(8))
                                .stroke(Stroke::new(1.0, theme::BORDER_SOFT))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ScrollArea::vertical()
                                        .id_salt("preview_text")
                                        .max_height(176.0)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            ui.set_min_width((inner_w - 24.0).max(80.0));
                                            ui.add(
                                                Label::new(
                                                    RichText::new(text)
                                                        .font(FontId::monospace(11.5))
                                                        .color(Color32::from_rgb(198, 206, 222)),
                                                )
                                                .wrap(),
                                            );
                                        });
                                });
                        } else {
                            let (area, _) =
                                ui.allocate_exact_size(vec2(inner_w, 148.0), Sense::hover());
                            let big = Rect::from_center_size(
                                area.center() - vec2(0.0, 10.0),
                                vec2(62.0, 62.0),
                            );
                            theme::paint_category_icon_at(ui.painter(), big, cat);
                            let msg = if cat == Category::Folder {
                                match self.preview_dir_count {
                                    Some(n) => format!(
                                        "{} {}",
                                        format_count(n),
                                        tr(lang, "items inside", "个项目")
                                    ),
                                    None => tr(lang, "Folder", "文件夹").to_string(),
                                }
                            } else if self.preview_failed
                                && !matches!(
                                    cat,
                                    Category::Audio
                                        | Category::Video
                                        | Category::Archive
                                        | Category::App
                                )
                            {
                                tr(
                                    lang,
                                    "No inline preview — press ↵ to open",
                                    "无法内嵌预览 — 按 ↵ 打开",
                                )
                                .to_string()
                            } else {
                                tr(
                                    lang,
                                    "Press ↵ to open with the default app",
                                    "按 ↵ 用默认应用打开",
                                )
                                .to_string()
                            };
                            ui.painter().text(
                                pos2(area.center().x, area.center().y + 42.0),
                                Align2::CENTER_CENTER,
                                msg,
                                FontId::proportional(12.0),
                                theme::TEXT_MUTED,
                            );
                        }

                        ui.add_space(10.0);
                        ui.painter().line_segment(
                            [
                                ui.cursor().min,
                                pos2(ui.cursor().min.x + inner_w, ui.cursor().min.y),
                            ],
                            Stroke::new(1.0, theme::BORDER_SOFT),
                        );
                        ui.add_space(8.0);

                        let used = self
                            .usage
                            .stats
                            .get(entry.path.as_ref())
                            .map(|s| (s.count, s.last_used));
                        let rows: Vec<(String, String)> = vec![
                            (tr(lang, "Kind", "类型").to_string(), kind_label.clone()),
                            (
                                tr(lang, "Modified", "修改时间").to_string(),
                                format_full_datetime(entry.mtime),
                            ),
                            (
                                tr(lang, "Location", "所在位置").to_string(),
                                self.friendly_path(entry.parent()),
                            ),
                            (
                                tr(lang, "Full Path", "完整路径").to_string(),
                                self.friendly_path(entry.path.as_ref()),
                            ),
                            (
                                tr(lang, "Used", "使用记录").to_string(),
                                match used {
                                    Some((count, last)) => format!(
                                        "{} {} · {}",
                                        count,
                                        tr(lang, "times", "次"),
                                        format_meta_date(last, lang)
                                    ),
                                    None => tr(lang, "Not opened yet", "尚未打开过").to_string(),
                                },
                            ),
                        ];
                        ScrollArea::vertical()
                            .id_salt("preview_meta")
                            .max_height((ui.available_height() - 4.0).max(80.0))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (label, value) in rows {
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            [64.0, 18.0],
                                            Label::new(
                                                RichText::new(label)
                                                    .size(11.0)
                                                    .color(theme::TEXT_MUTED),
                                            ),
                                        );
                                        ui.add(
                                            Label::new(
                                                RichText::new(value)
                                                    .size(11.5)
                                                    .color(theme::TEXT_DIM),
                                            )
                                            .wrap(),
                                        );
                                    });
                                    ui.add_space(3.0);
                                }
                            });
                    });
            },
        );
    }
}

fn read_text_preview(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    let limit = 48 * 1024;
    file.by_ref()
        .take(limit as u64)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.is_empty() {
        return Some("(empty file)".to_string());
    }
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&buf);
    let trimmed: String = text.chars().take(6000).collect();
    Some(trimmed)
}
