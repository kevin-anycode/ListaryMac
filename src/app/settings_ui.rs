//! Settings window: all Listary-style customization (hotkeys, filters, commands, web searches,
//! actions, indexing, favorites, about).

use super::launcher_ui::paint_elided;
use super::*;
use crate::config::{
    ActionConfig, FavoriteConfig, FilterConfig, FilterTarget, IndexConfig, WebSearchConfig,
};

const LIST_W: f32 = 250.0;

fn card<R>(ui: &mut Ui, title: Option<&str>, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(theme::BG_BAR)
        .stroke(Stroke::new(1.0, theme::BORDER_SOFT))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(t) = title {
                ui.label(
                    RichText::new(t)
                        .size(12.5)
                        .color(theme::TEXT_MUTED)
                        .strong(),
                );
                ui.add_space(8.0);
            }
            add(ui)
        })
        .inner
}

fn hint(ui: &mut Ui, text: &str) {
    ui.add_space(1.0);
    ui.label(RichText::new(text).size(11.5).color(theme::TEXT_MUTED));
    ui.add_space(4.0);
}

fn error_text(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(theme::DANGER));
    ui.add_space(4.0);
}

fn text_field(ui: &mut Ui, value: &mut String) -> egui::Response {
    ui.add(
        TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 6)),
    )
}

fn text_area(ui: &mut Ui, value: &mut String, rows: usize) -> egui::Response {
    ui.add(
        TextEdit::multiline(value)
            .desired_rows(rows)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 6)),
    )
}

fn labeled_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [166.0, 26.0],
            Label::new(RichText::new(label).size(13.0).color(theme::TEXT_DIM)),
        );
        add(ui);
    });
    ui.add_space(4.0);
}

fn hotkey_combo(ui: &mut Ui, id: &str, value: &mut String, presets: &[&str]) {
    let mut all: Vec<String> = presets.iter().map(|s| s.to_string()).collect();
    if !all.iter().any(|p| p == value) && !value.trim().is_empty() {
        all.push(value.clone());
    }
    egui::ComboBox::from_id_salt(id)
        .width(220.0)
        .selected_text(format!("{}  ({})", pretty_hotkey(value), value))
        .show_ui(ui, |ui| {
            for p in all {
                ui.selectable_value(value, p.clone(), format!("{}  ({})", pretty_hotkey(&p), p));
            }
        });
}

fn primary_button(ui: &mut Ui, label: &str) -> egui::Response {
    let btn = Button::new(RichText::new(label).size(13.5).color(Color32::WHITE))
        .fill(theme::ACCENT)
        .stroke(Stroke::NONE)
        .corner_radius(8)
        .min_size(vec2(84.0, 32.0));
    ui.add(btn)
}

fn secondary_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let btn = Button::new(RichText::new(label).size(13.5).color(if enabled {
        theme::TEXT
    } else {
        theme::TEXT_MUTED
    }))
    .fill(if enabled {
        theme::BG_ELEVATED
    } else {
        theme::BG_INPUT
    })
    .stroke(Stroke::new(
        1.0,
        if enabled {
            theme::BORDER
        } else {
            theme::BORDER_SOFT
        },
    ))
    .corner_radius(8)
    .min_size(vec2(84.0, 32.0));
    ui.add_enabled(enabled, btn)
}

fn paint_list_row(
    ui: &Ui,
    rect: Rect,
    selected: bool,
    hovered: bool,
    title: &str,
    subtitle: &str,
    enabled: bool,
) {
    let row = rect.shrink2(vec2(0.0, 2.0));
    let p = ui.painter();
    if selected {
        p.rect_filled(row, CornerRadius::same(9), theme::ACCENT_SOFT);
    } else if hovered {
        p.rect_filled(row, CornerRadius::same(9), theme::BG_HOVER);
    }
    if selected {
        let bar = Rect::from_min_size(
            pos2(row.left() + 2.0, row.top() + 8.0),
            vec2(3.0, row.height() - 16.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), theme::ACCENT);
    }
    let title_col = if enabled {
        theme::TEXT
    } else {
        theme::TEXT_MUTED
    };
    let title_job = highlighted_name_job(title, &[], 13.5, row.width() - 42.0);
    p.galley(
        pos2(row.left() + 14.0, row.top() + 6.0),
        p.layout_job(title_job),
        title_col,
    );
    let mut sub = egui::text::LayoutJob::default();
    sub.wrap.max_width = row.width() - 44.0;
    sub.wrap.max_rows = 1;
    sub.wrap.break_anywhere = true;
    sub.wrap.overflow_character = Some('…');
    sub.append(
        subtitle,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(11.5),
            color: theme::TEXT_MUTED,
            ..Default::default()
        },
    );
    p.galley(
        pos2(row.left() + 14.0, row.top() + 25.0),
        p.layout_job(sub),
        theme::TEXT_MUTED,
    );
    let dot = pos2(row.right() - 14.0, row.center().y);
    p.circle_filled(
        dot,
        3.5,
        if enabled {
            theme::SUCCESS
        } else {
            Color32::from_rgb(92, 99, 114)
        },
    );
}

impl ListaryApp {
    pub(super) fn settings_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let lang = self.settings.general.language;

        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.apply_settings_from_ui(&ctx, true);
            return;
        }

        ui.painter()
            .rect_filled(full, CornerRadius::same(16), theme::BG);

        // ---- Sidebar ----
        let sidebar_w = 212.0;
        let sidebar = Rect::from_min_max(full.min, pos2(full.left() + sidebar_w, full.max.y));
        let sb_rr = CornerRadius {
            nw: 16,
            ne: 0,
            sw: 16,
            se: 0,
        };
        ui.painter().rect_filled(sidebar, sb_rr, theme::BG_BAR);
        ui.painter().line_segment(
            [
                pos2(sidebar.right(), full.top()),
                pos2(sidebar.right(), full.bottom()),
            ],
            Stroke::new(1.0, theme::BORDER_SOFT),
        );

        let current_tab = self.settings_tab;
        let mut switch_tab: Option<SettingsTab> = None;
        let sidebar_inner = sidebar.shrink2(vec2(12.0, 16.0));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(sidebar_inner)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                    theme::paint_category_icon_at(ui.painter(), r, Category::App);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        ui.label(
                            RichText::new("ListaryMac")
                                .size(16.0)
                                .color(theme::TEXT)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("v{}", APP_VERSION))
                                .size(10.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(18.0);
                for tab in SettingsTab::ALL {
                    let active = tab == current_tab;
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                    let row = rect.shrink2(vec2(0.0, 2.0));
                    if active {
                        ui.painter()
                            .rect_filled(row, CornerRadius::same(9), theme::ACCENT_SOFT);
                        let bar = Rect::from_min_size(
                            pos2(row.left() + 2.0, row.top() + 8.0),
                            vec2(3.0, row.height() - 16.0),
                        );
                        ui.painter()
                            .rect_filled(bar, CornerRadius::same(2), theme::ACCENT);
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(row, CornerRadius::same(9), theme::BG_HOVER);
                    }
                    ui.painter().text(
                        pos2(row.left() + 16.0, row.center().y),
                        Align2::LEFT_CENTER,
                        tab.title(lang),
                        FontId::proportional(14.0),
                        if active { theme::TEXT } else { theme::TEXT_DIM },
                    );
                    if resp.clicked() {
                        switch_tab = Some(tab);
                    }
                }
            },
        );
        if let Some(tab) = switch_tab {
            self.switch_settings_tab(tab);
        }

        // Sidebar footer (drawn directly).
        let sbx = sidebar.left() + 24.0;
        let sby = sidebar.bottom() - 64.0;
        ui.painter().text(
            pos2(sbx, sby),
            Align2::LEFT_CENTER,
            format!(
                "{}  {}   ·   {}  {}",
                tr(lang, "Search", "搜索"),
                pretty_hotkey(&self.config.general.search_hotkey),
                tr(lang, "Switch", "切换"),
                pretty_hotkey(&self.config.general.quick_switch_hotkey),
            ),
            FontId::proportional(11.0),
            theme::TEXT_MUTED,
        );
        let granted = macos::is_accessibility_trusted();
        ui.painter().circle_filled(
            pos2(sbx + 4.0, sby + 24.0),
            3.5,
            if granted { theme::SUCCESS } else { theme::WARN },
        );
        ui.painter().text(
            pos2(sbx + 14.0, sby + 24.0),
            Align2::LEFT_CENTER,
            if granted {
                tr(lang, "Accessibility: granted", "辅助功能权限：已授权")
            } else {
                tr(lang, "Accessibility: not granted", "辅助功能权限：未授权")
            },
            FontId::proportional(11.0),
            theme::TEXT_MUTED,
        );

        // ---- Header ----
        let main_left = sidebar.right() + 1.0;
        let header_rect = Rect::from_min_max(
            pos2(main_left + 24.0, full.top() + 16.0),
            pos2(full.right() - 24.0, full.top() + 80.0),
        );
        let tab = self.settings_tab;
        let dirty = self.settings != self.config;
        let mut apply_clicked = false;
        let mut done_clicked = false;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(header_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(tab.title(lang)).size(22.0).color(theme::TEXT));
                    ui.add_space(1.0);
                    ui.label(
                        RichText::new(tab.subtitle(lang))
                            .size(12.0)
                            .color(theme::TEXT_DIM),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, tr(lang, "Done", "完成")).clicked() {
                        done_clicked = true;
                    }
                    ui.add_space(8.0);
                    if secondary_button(ui, tr(lang, "Apply", "应用"), dirty).clicked() {
                        apply_clicked = true;
                    }
                    if self.settings_saved_flash.is_some() {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!("✓ {}", tr(lang, "Saved", "已保存")))
                                .size(12.0)
                                .color(theme::SUCCESS),
                        );
                    }
                });
            },
        );
        if apply_clicked {
            self.apply_settings_from_ui(&ctx, false);
        }
        if done_clicked {
            self.apply_settings_from_ui(&ctx, true);
            return;
        }

        // ---- Body ----
        let mut body_top = full.top() + 92.0;
        if let Some(err) = self.settings_error.clone() {
            let banner = Rect::from_min_max(
                pos2(main_left + 24.0, body_top),
                pos2(full.right() - 24.0, body_top + 36.0),
            );
            ui.painter()
                .rect_filled(banner, CornerRadius::same(9), Color32::from_rgb(66, 32, 38));
            ui.painter().rect_stroke(
                banner,
                CornerRadius::same(9),
                Stroke::new(1.0, Color32::from_rgb(140, 64, 72)),
                egui::StrokeKind::Inside,
            );
            paint_elided(
                ui.painter(),
                pos2(banner.left() + 14.0, banner.center().y),
                Align2::LEFT_CENTER,
                &err,
                FontId::proportional(12.5),
                Color32::from_rgb(255, 174, 174),
                banner.width() - 28.0,
            );
            body_top += 46.0;
        }
        let body_rect = Rect::from_min_max(
            pos2(main_left + 24.0, body_top),
            pos2(full.right() - 24.0, full.bottom() - 18.0),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(body_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| match tab {
                SettingsTab::General => self.settings_general(ui, lang),
                SettingsTab::Filters => self.settings_filters(ui, lang),
                SettingsTab::Commands => self.settings_commands(ui, lang),
                SettingsTab::Web => self.settings_web(ui, lang),
                SettingsTab::Actions => self.settings_actions(ui, lang),
                SettingsTab::Index => self.settings_index(ui, lang),
                SettingsTab::Favorites => self.settings_favorites(ui, lang),
                SettingsTab::About => self.settings_about(ui, lang),
            },
        );
    }

    // -----------------------------------------------------------------------------------------
    // General
    // -----------------------------------------------------------------------------------------

    fn settings_general(&mut self, ui: &mut Ui, lang: Lang) {
        let ctx = ui.ctx().clone();
        ScrollArea::vertical()
            .id_salt("settings_general")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 8.0).max(200.0));
                card(ui, Some(tr(lang, "Appearance & Startup", "外观与启动")), |ui| {
                    labeled_row(ui, tr(lang, "Language", "界面语言"), |ui| {
                        egui::ComboBox::from_id_salt("set_lang")
                            .width(220.0)
                            .selected_text(self.settings.general.language.label())
                            .show_ui(ui, |ui| {
                                let zh = Lang::Zh;
                                let en = Lang::En;
                                ui.selectable_value(&mut self.settings.general.language, zh, zh.label());
                                ui.selectable_value(&mut self.settings.general.language, en, en.label());
                            });
                    });
                    labeled_row(ui, tr(lang, "Start at login", "登录时启动"), |ui| {
                        ui.checkbox(
                            &mut self.settings.general.start_at_login,
                            tr(lang, "Launch ListaryMac automatically when you log in", "登录 Mac 后自动启动 ListaryMac"),
                        );
                    });
                    labeled_row(ui, tr(lang, "Preview pane", "预览面板"), |ui| {
                        ui.checkbox(
                            &mut self.settings.general.preview_default,
                            tr(lang, "Open the preview pane by default (⌥P toggles it)", "默认打开预览面板（⌥P 切换）"),
                        );
                    });
                    labeled_row(ui, tr(lang, "Max results", "最大结果数"), |ui| {
                        egui::ComboBox::from_id_salt("set_max_results")
                            .width(120.0)
                            .selected_text(self.settings.general.max_results.to_string())
                            .show_ui(ui, |ui| {
                                for n in [100usize, 200, 300, 500, 1000] {
                                    ui.selectable_value(&mut self.settings.general.max_results, n, n.to_string());
                                }
                            });
                    });
                });
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "Global Hotkeys", "全局热键")), |ui| {
                    labeled_row(ui, tr(lang, "Search window", "搜索窗口"), |ui| {
                        hotkey_combo(ui, "set_hk_search", &mut self.settings.general.search_hotkey, SEARCH_HOTKEY_PRESETS);
                    });
                    hint(
                        ui,
                        tr(
                            lang,
                            "Opens this launcher from any app. Press Apply to register the new hotkey.",
                            "在任意应用中呼出搜索窗口。点击“应用”后重新注册热键。",
                        ),
                    );
                    labeled_row(ui, tr(lang, "Quick Switch", "快速切换"), |ui| {
                        hotkey_combo(ui, "set_hk_quick", &mut self.settings.general.quick_switch_hotkey, QUICK_SWITCH_HOTKEY_PRESETS);
                    });
                    hint(
                        ui,
                        tr(
                            lang,
                            "Opens the folder picker that jumps the active Open/Save dialog to a folder.",
                            "打开文件夹选择器，让当前的“打开/存储”对话框跳转到所选文件夹。",
                        ),
                    );
                    if let Some(err) = self.hotkey_error.clone() {
                        error_text(ui, &err);
                    }
                });
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "Quick Switch Permission", "快速切换权限")), |ui| {
                    let granted = macos::is_accessibility_trusted();
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, if granted { theme::SUCCESS } else { theme::WARN });
                        ui.label(
                            RichText::new(if granted {
                                tr(lang, "Accessibility permission granted", "辅助功能权限已授权")
                            } else {
                                tr(lang, "Accessibility permission required", "需要辅助功能权限")
                            })
                            .size(13.0)
                            .color(if granted { theme::SUCCESS } else { theme::WARN }),
                        );
                        if !granted && ui.button(tr(lang, "Open System Settings", "打开系统设置")).clicked() {
                            macos::open_accessibility_settings();
                        }
                        if ui.button(tr(lang, "Re-check", "重新检查")).clicked() {
                            ctx.request_repaint();
                        }
                    });
                    hint(
                        ui,
                        tr(
                            lang,
                            "Quick Switch simulates ⌘⇧G, types the folder path and presses Return in the target file dialog. macOS requires Accessibility permission for this.",
                            "快速切换会在目标文件对话框中模拟 ⌘⇧G、输入文件夹路径并按回车。macOS 要求授予“辅助功能”权限。",
                        ),
                    );
                });
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "Tips", "小贴士")), |ui| {
                    hint(
                        ui,
                        tr(
                            lang,
                            "• Type directly to search; filters like folder:, doc: or ext:pdf can be added as chips or typed in the query.",
                            "• 直接输入即可搜索；folder:、doc:、ext:pdf 等过滤器可点击上方标签，也可手动输入。",
                        ),
                    );
                    hint(
                        ui,
                        tr(
                            lang,
                            "• Ranking learns from your habits: frequently and recently opened items rise, and favorites get a boost.",
                            "• 排序会学习你的使用习惯：经常/最近打开的项目会靠前，收藏夹也会获得加权。",
                        ),
                    );
                    hint(
                        ui,
                        tr(
                            lang,
                            "• Ctrl+O, Tab or → open the Actions menu; Option+P previews; ⌘D favorites; ⌘⇧C copies the path.",
                            "• Ctrl+O、Tab 或 → 打开动作菜单；Option+P 预览；⌘D 收藏；⌘⇧C 复制路径。",
                        ),
                    );
                });
                ui.add_space(10.0);
            });
    }

    // -----------------------------------------------------------------------------------------
    // Filters
    // -----------------------------------------------------------------------------------------

    fn list_header(ui: &mut Ui, title: &str) -> (bool, bool) {
        let mut add = false;
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .size(13.0)
                    .color(theme::TEXT_DIM)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("+").on_hover_text("Add").clicked() {
                    add = true;
                }
                if ui.small_button("−").on_hover_text("Remove").clicked() {
                    remove = true;
                }
            });
        });
        ui.add_space(4.0);
        (add, remove)
    }

    fn settings_filters(&mut self, ui: &mut Ui, lang: Lang) {
        let area = ui.available_rect_before_wrap();
        let list_rect = Rect::from_min_max(area.min, pos2(area.left() + LIST_W, area.max.y));
        let editor_rect =
            Rect::from_min_max(pos2(area.left() + LIST_W + 16.0, area.top()), area.max);
        let selected = self
            .settings_selected
            .min(self.settings.filters.len().saturating_sub(1));
        let mut new_selected: Option<usize> = None;
        let mut add_clicked = false;
        let mut remove_clicked = false;

        {
            let filters = &self.settings.filters;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(list_rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    let (add, remove) = Self::list_header(
                        ui,
                        &format!("{} ({})", tr(lang, "Filters", "过滤器"), filters.len()),
                    );
                    add_clicked = add;
                    remove_clicked = remove;
                    ScrollArea::vertical()
                        .id_salt("filters_list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (i, f) in filters.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 44.0),
                                    Sense::click(),
                                );
                                let title = f.display_name(lang);
                                let sub = format!(
                                    "{}:  {}",
                                    f.keyword,
                                    match f.target {
                                        FilterTarget::Any => tr(lang, "Any type", "任意类型"),
                                        FilterTarget::Folder => tr(lang, "Folders", "文件夹"),
                                        FilterTarget::File => tr(lang, "Files", "文件"),
                                        FilterTarget::App => tr(lang, "Applications", "应用程序"),
                                        FilterTarget::Extensions =>
                                            tr(lang, "File types", "指定扩展名"),
                                    }
                                );
                                paint_list_row(
                                    ui,
                                    rect,
                                    i == selected,
                                    resp.hovered() && i != selected,
                                    title,
                                    &sub,
                                    f.enabled,
                                );
                                if resp.clicked() {
                                    new_selected = Some(i);
                                }
                            }
                        });
                },
            );
        }

        if let Some(i) = new_selected
            && i != self.settings_selected
        {
            self.settings_selected = i;
            self.settings_buf_key = None;
        }
        if add_clicked {
            self.settings.filters.push(FilterConfig {
                enabled: true,
                keyword: "new".into(),
                name_en: "New Filter".into(),
                name_zh: "新过滤器".into(),
                target: FilterTarget::Any,
                extensions: Vec::new(),
                scope: Vec::new(),
                extra_query: String::new(),
            });
            self.settings_selected = self.settings.filters.len() - 1;
            self.settings_buf_key = None;
        }
        if remove_clicked && !self.settings.filters.is_empty() {
            let idx = self.settings_selected.min(self.settings.filters.len() - 1);
            self.settings.filters.remove(idx);
            self.settings_selected = idx.min(self.settings.filters.len().saturating_sub(1));
            self.settings_buf_key = None;
        }
        self.sync_settings_buffers();

        let idx = self.settings_selected;
        let ext_buf = &mut self.settings_ext_buf;
        let scope_buf = &mut self.settings_scope_buf;
        let Some(f) = self.settings.filters.get_mut(idx) else {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(editor_rect)
                    .layout(Layout::top_down(Align::Center)),
                |ui| {
                    ui.add_space(60.0);
                    ui.label(
                        RichText::new(tr(lang, "Click + to create a filter", "点击 + 新建过滤器"))
                            .color(theme::TEXT_MUTED),
                    );
                },
            );
            return;
        };
        ui.scope_builder(
            UiBuilder::new().max_rect(editor_rect).layout(Layout::top_down(Align::Min)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("filter_editor")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 8.0).max(200.0));
                        card(ui, None, |ui| {
                            labeled_row(ui, tr(lang, "Enabled", "启用"), |ui| {
                                ui.checkbox(&mut f.enabled, "");
                            });
                            labeled_row(ui, tr(lang, "Keyword", "关键字"), |ui| {
                                text_field(ui, &mut f.keyword);
                            });
                            hint(
                                ui,
                                tr(
                                    lang,
                                    "Type keyword: anywhere in the query, e.g. “report doc:” or “pic: holiday”. Keywords are case-insensitive.",
                                    "在搜索词任意位置输入“关键字:”，例如“report doc:”或“pic: holiday”。关键字不区分大小写。",
                                ),
                            );
                            labeled_row(ui, tr(lang, "Name (English)", "名称（英文）"), |ui| {
                                text_field(ui, &mut f.name_en);
                            });
                            labeled_row(ui, tr(lang, "Name (Chinese)", "名称（中文）"), |ui| {
                                text_field(ui, &mut f.name_zh);
                            });
                            labeled_row(ui, tr(lang, "Search for", "搜索对象"), |ui| {
                                let current = match f.target {
                                    FilterTarget::Any => tr(lang, "Anything", "任意类型"),
                                    FilterTarget::Folder => tr(lang, "Folders", "文件夹"),
                                    FilterTarget::File => tr(lang, "Files", "文件"),
                                    FilterTarget::App => tr(lang, "Applications", "应用程序"),
                                    FilterTarget::Extensions => tr(lang, "File types / extensions", "指定文件类型"),
                                };
                                egui::ComboBox::from_id_salt("filter_target")
                                    .width(240.0)
                                    .selected_text(current)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut f.target, FilterTarget::Any, tr(lang, "Anything", "任意类型"));
                                        ui.selectable_value(&mut f.target, FilterTarget::Folder, tr(lang, "Folders", "文件夹"));
                                        ui.selectable_value(&mut f.target, FilterTarget::File, tr(lang, "Files", "文件"));
                                        ui.selectable_value(&mut f.target, FilterTarget::App, tr(lang, "Applications", "应用程序"));
                                        ui.selectable_value(&mut f.target, FilterTarget::Extensions, tr(lang, "File types / extensions", "指定文件类型"));
                                    });
                            });
                            if f.target == FilterTarget::Extensions {
                                labeled_row(ui, tr(lang, "Extensions", "扩展名"), |ui| {
                                    let resp = text_field(ui, ext_buf);
                                    if resp.changed() {
                                        f.extensions = ext_buf
                                            .split([';', ',', ' '])
                                            .map(|e| e.trim().trim_start_matches('.').to_lowercase())
                                            .filter(|e| !e.is_empty())
                                            .collect();
                                    }
                                });
                                hint(
                                    ui,
                                    tr(
                                        lang,
                                        "Separate with ';' — for example pdf; docx; xlsx (no leading dot).",
                                        "用英文分号分隔，例如 pdf; docx; xlsx（无需输入点号）。",
                                    ),
                                );
                            }
                            labeled_row(ui, tr(lang, "Search in", "搜索范围"), |ui| {
                                let resp = text_area(ui, scope_buf, 2);
                                if resp.changed() {
                                    f.scope = scope_buf
                                        .lines()
                                        .map(|l| l.trim().to_string())
                                        .filter(|l| !l.is_empty())
                                        .collect();
                                }
                            });
                            hint(
                                ui,
                                tr(
                                    lang,
                                    "One folder per line; leave empty to search everywhere. Supports ~ for your home folder.",
                                    "每行一个文件夹；留空表示搜索所有位置。支持 ~ 代表用户主目录。",
                                ),
                            );
                            labeled_row(ui, tr(lang, "Extra keywords", "附加关键词"), |ui| {
                                text_field(ui, &mut f.extra_query);
                            });
                            hint(
                                ui,
                                tr(
                                    lang,
                                    "Added to every search that uses this filter. Example: “project a”.",
                                    "使用该过滤器时自动附加到搜索词中，例如填写“项目A”。",
                                ),
                            );
                        });
                        ui.add_space(10.0);
                    });
            },
        );
    }

    // -----------------------------------------------------------------------------------------
    // Commands
    // -----------------------------------------------------------------------------------------

    fn settings_commands(&mut self, ui: &mut Ui, lang: Lang) {
        let area = ui.available_rect_before_wrap();
        let list_rect = Rect::from_min_max(area.min, pos2(area.left() + LIST_W, area.max.y));
        let editor_rect =
            Rect::from_min_max(pos2(area.left() + LIST_W + 16.0, area.top()), area.max);
        let selected = self
            .settings_selected
            .min(self.settings.commands.len().saturating_sub(1));
        let mut new_selected: Option<usize> = None;
        let mut add_clicked = false;
        let mut remove_clicked = false;
        {
            let commands = &self.settings.commands;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(list_rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    let (add, remove) = Self::list_header(
                        ui,
                        &format!("{} ({})", tr(lang, "Commands", "命令"), commands.len()),
                    );
                    add_clicked = add;
                    remove_clicked = remove;
                    ScrollArea::vertical()
                        .id_salt("commands_list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (i, c) in commands.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 44.0),
                                    Sense::click(),
                                );
                                paint_list_row(
                                    ui,
                                    rect,
                                    i == selected,
                                    resp.hovered() && i != selected,
                                    c.title(lang),
                                    &format!("{} · {}", c.keyword, c.program),
                                    c.enabled,
                                );
                                if resp.clicked() {
                                    new_selected = Some(i);
                                }
                            }
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(tr(lang, "Built-in commands", "内置命令"))
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED)
                                    .strong(),
                            );
                            ui.add_space(4.0);
                            for (kw, b) in crate::query::BUILTIN_COMMANDS {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(*kw)
                                            .size(12.0)
                                            .color(theme::ACCENT_TEXT)
                                            .monospace(),
                                    );
                                    ui.label(
                                        RichText::new(b.title(lang))
                                            .size(12.0)
                                            .color(theme::TEXT_DIM),
                                    );
                                });
                            }
                        });
                },
            );
        }
        if let Some(i) = new_selected
            && i != self.settings_selected
        {
            self.settings_selected = i;
        }
        if add_clicked {
            self.settings.commands.push(CommandConfig {
                enabled: true,
                keyword: "mycmd".into(),
                title_en: "New Command".into(),
                title_zh: "新命令".into(),
                program: "/usr/bin/open".into(),
                args: "\"{query}\"".into(),
                workdir: String::new(),
                silent: false,
                admin: false,
            });
            self.settings_selected = self.settings.commands.len() - 1;
        }
        if remove_clicked && !self.settings.commands.is_empty() {
            let idx = self.settings_selected.min(self.settings.commands.len() - 1);
            self.settings.commands.remove(idx);
            self.settings_selected = idx.min(self.settings.commands.len().saturating_sub(1));
        }

        let idx = self.settings_selected;
        let Some(c) = self.settings.commands.get_mut(idx) else {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(editor_rect)
                    .layout(Layout::top_down(Align::Center)),
                |ui| {
                    ui.add_space(60.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Click + to create a custom command",
                            "点击 + 新建自定义命令",
                        ))
                        .color(theme::TEXT_MUTED),
                    );
                },
            );
            return;
        };
        ui.scope_builder(
            UiBuilder::new().max_rect(editor_rect).layout(Layout::top_down(Align::Min)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("command_editor")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 8.0).max(200.0));
                        card(ui, None, |ui| {
                            labeled_row(ui, tr(lang, "Enabled", "启用"), |ui| {
                                ui.checkbox(&mut c.enabled, "");
                            });
                            labeled_row(ui, tr(lang, "Keyword", "关键字"), |ui| {
                                text_field(ui, &mut c.keyword);
                            });
                            hint(ui, tr(lang, "Type “keyword arguments” in the search bar, e.g. “mycmd ~/Desktop”.", "在搜索栏输入“关键字 参数”，例如“mycmd ~/Desktop”。"));
                            labeled_row(ui, tr(lang, "Title (English)", "标题（英文）"), |ui| {
                                text_field(ui, &mut c.title_en);
                            });
                            labeled_row(ui, tr(lang, "Title (Chinese)", "标题（中文）"), |ui| {
                                text_field(ui, &mut c.title_zh);
                            });
                            labeled_row(ui, tr(lang, "Program", "程序"), |ui| {
                                text_field(ui, &mut c.program);
                            });
                            hint(ui, tr(lang, "An absolute path or a program name looked up in PATH.", "可以是绝对路径，或 PATH 中的程序名。"));
                            labeled_row(ui, tr(lang, "Arguments", "参数"), |ui| {
                                text_field(ui, &mut c.args);
                            });
                            hint(
                                ui,
                                tr(
                                    lang,
                                    "Placeholders: {query} (text after the keyword) and {current_folder} (current/home folder). Shell-style quotes are supported.",
                                    "占位符：{query}（关键字后的内容）和 {current_folder}（当前/主目录）。支持引号分组。",
                                ),
                            );
                            labeled_row(ui, tr(lang, "Working directory", "工作目录"), |ui| {
                                text_field(ui, &mut c.workdir);
                            });
                            hint(ui, tr(lang, "Empty = current folder (or home). Supports ~ and placeholders.", "留空表示当前文件夹（或主目录）。支持 ~ 与占位符。"));
                            labeled_row(ui, tr(lang, "Options", "选项"), |ui| {
                                ui.checkbox(&mut c.silent, tr(lang, "Silent (background)", "静默运行（后台）"));
                                ui.add_space(10.0);
                                ui.checkbox(&mut c.admin, tr(lang, "Run as administrator", "以管理员身份运行"));
                            });
                            hint(ui, tr(lang, "On macOS, “Run as administrator” uses the standard authorization prompt (osascript).", "在 macOS 上，“以管理员身份运行”会弹出系统授权对话框（osascript）。"));
                        });
                        ui.add_space(10.0);
                    });
            },
        );
    }

    // -----------------------------------------------------------------------------------------
    // Web Search
    // -----------------------------------------------------------------------------------------

    fn settings_web(&mut self, ui: &mut Ui, lang: Lang) {
        let area = ui.available_rect_before_wrap();
        let list_rect = Rect::from_min_max(area.min, pos2(area.left() + LIST_W, area.max.y));
        let editor_rect =
            Rect::from_min_max(pos2(area.left() + LIST_W + 16.0, area.top()), area.max);
        let selected = self
            .settings_selected
            .min(self.settings.web_searches.len().saturating_sub(1));
        let mut new_selected: Option<usize> = None;
        let mut add_clicked = false;
        let mut remove_clicked = false;
        {
            let webs = &self.settings.web_searches;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(list_rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    let (add, remove) = Self::list_header(
                        ui,
                        &format!("{} ({})", tr(lang, "Web Searches", "网络搜索"), webs.len()),
                    );
                    add_clicked = add;
                    remove_clicked = remove;
                    ScrollArea::vertical()
                        .id_salt("web_list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (i, w) in webs.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 44.0),
                                    Sense::click(),
                                );
                                paint_list_row(
                                    ui,
                                    rect,
                                    i == selected,
                                    resp.hovered() && i != selected,
                                    w.title(lang),
                                    &format!("{}  →  {}", w.keyword, w.url_template),
                                    w.enabled,
                                );
                                if resp.clicked() {
                                    new_selected = Some(i);
                                }
                            }
                        });
                },
            );
        }
        if let Some(i) = new_selected
            && i != self.settings_selected
        {
            self.settings_selected = i;
        }
        if add_clicked {
            self.settings.web_searches.push(WebSearchConfig {
                enabled: true,
                keyword: "new".into(),
                title_en: "New Site".into(),
                title_zh: "新站点".into(),
                url_template: "https://example.com/search?q={query}".into(),
            });
            self.settings_selected = self.settings.web_searches.len() - 1;
        }
        if remove_clicked && !self.settings.web_searches.is_empty() {
            let idx = self
                .settings_selected
                .min(self.settings.web_searches.len() - 1);
            self.settings.web_searches.remove(idx);
            self.settings_selected = idx.min(self.settings.web_searches.len().saturating_sub(1));
        }

        let idx = self.settings_selected;
        let Some(w) = self.settings.web_searches.get_mut(idx) else {
            return;
        };
        ui.scope_builder(
            UiBuilder::new().max_rect(editor_rect).layout(Layout::top_down(Align::Min)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("web_editor")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 8.0).max(200.0));
                        card(ui, None, |ui| {
                            labeled_row(ui, tr(lang, "Enabled", "启用"), |ui| {
                                ui.checkbox(&mut w.enabled, "");
                            });
                            labeled_row(ui, tr(lang, "Keyword", "关键字"), |ui| {
                                text_field(ui, &mut w.keyword);
                            });
                            hint(
                                ui,
                                tr(
                                    lang,
                                    "Type “keyword Space query” and press Enter, e.g. “g rust async”. Typing just the keyword shows this card.",
                                    "输入“关键字 空格 搜索内容”并回车，例如“g rust async”。只输入关键字时会显示此卡片。",
                                ),
                            );
                            labeled_row(ui, tr(lang, "Title (English)", "标题（英文）"), |ui| {
                                text_field(ui, &mut w.title_en);
                            });
                            labeled_row(ui, tr(lang, "Title (Chinese)", "标题（中文）"), |ui| {
                                text_field(ui, &mut w.title_zh);
                            });
                            labeled_row(ui, tr(lang, "URL", "网址"), |ui| {
                                text_field(ui, &mut w.url_template);
                            });
                            hint(
                                ui,
                                tr(
                                    lang,
                                    "Use {query} where the search text should go. The query is percent-encoded automatically.",
                                    "用 {query} 表示搜索内容的位置，搜索词会自动进行 URL 编码。",
                                ),
                            );
                        });
                        ui.add_space(10.0);
                    });
            },
        );
    }

    // -----------------------------------------------------------------------------------------
    // Actions
    // -----------------------------------------------------------------------------------------

    fn settings_actions(&mut self, ui: &mut Ui, lang: Lang) {
        let area = ui.available_rect_before_wrap();
        let list_rect = Rect::from_min_max(area.min, pos2(area.left() + LIST_W, area.max.y));
        let editor_rect =
            Rect::from_min_max(pos2(area.left() + LIST_W + 16.0, area.top()), area.max);
        let selected = self
            .settings_selected
            .min(self.settings.actions.len().saturating_sub(1));
        let mut new_selected: Option<usize> = None;
        let mut add_clicked = false;
        let mut remove_clicked = false;
        {
            let actions_cfg = &self.settings.actions;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(list_rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    let (add, remove) = Self::list_header(
                        ui,
                        &format!(
                            "{} ({})",
                            tr(lang, "Custom Actions", "自定义动作"),
                            actions_cfg.len()
                        ),
                    );
                    add_clicked = add;
                    remove_clicked = remove;
                    ScrollArea::vertical()
                        .id_salt("actions_list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (i, a) in actions_cfg.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 44.0),
                                    Sense::click(),
                                );
                                paint_list_row(
                                    ui,
                                    rect,
                                    i == selected,
                                    resp.hovered() && i != selected,
                                    a.title(lang),
                                    &format!("{} {}", a.program, a.args),
                                    a.enabled,
                                );
                                if resp.clicked() {
                                    new_selected = Some(i);
                                }
                            }
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(tr(lang, "Built-in actions", "内置动作"))
                                    .size(11.5)
                                    .color(theme::TEXT_MUTED)
                                    .strong(),
                            );
                            ui.add_space(4.0);
                            for line in [
                                tr(
                                    lang,
                                    "Open · Open Containing Folder",
                                    "打开 · 打开所在文件夹",
                                ),
                                tr(lang, "Copy / Cut / Paste files", "复制 / 剪切 / 粘贴文件"),
                                tr(lang, "Copy Path · Move to Trash", "复制路径 · 移到废纸篓"),
                                tr(
                                    lang,
                                    "Add to Favorites · Open in Terminal",
                                    "添加到收藏夹 · 在终端中打开",
                                ),
                            ] {
                                ui.label(
                                    RichText::new(format!("• {line}"))
                                        .size(12.0)
                                        .color(theme::TEXT_DIM),
                                );
                            }
                        });
                },
            );
        }
        if let Some(i) = new_selected
            && i != self.settings_selected
        {
            self.settings_selected = i;
        }
        if add_clicked {
            self.settings.actions.push(ActionConfig {
                enabled: true,
                keyword: String::new(),
                title_en: "New Action".into(),
                title_zh: "新动作".into(),
                program: "/usr/bin/open".into(),
                args: "-a TextEdit \"{action_path}\"".into(),
                workdir: String::new(),
                silent: false,
                admin: false,
            });
            self.settings_selected = self.settings.actions.len() - 1;
        }
        if remove_clicked && !self.settings.actions.is_empty() {
            let idx = self.settings_selected.min(self.settings.actions.len() - 1);
            self.settings.actions.remove(idx);
            self.settings_selected = idx.min(self.settings.actions.len().saturating_sub(1));
        }

        let idx = self.settings_selected;
        let Some(a) = self.settings.actions.get_mut(idx) else {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(editor_rect)
                    .layout(Layout::top_down(Align::Center)),
                |ui| {
                    ui.add_space(60.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Click + to add an action to the Ctrl+O menu",
                            "点击 + 向 Ctrl+O 动作菜单添加动作",
                        ))
                        .color(theme::TEXT_MUTED),
                    );
                },
            );
            return;
        };
        ui.scope_builder(
            UiBuilder::new().max_rect(editor_rect).layout(Layout::top_down(Align::Min)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("action_editor")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 8.0).max(200.0));
                        card(ui, None, |ui| {
                            labeled_row(ui, tr(lang, "Enabled", "启用"), |ui| {
                                ui.checkbox(&mut a.enabled, "");
                            });
                            labeled_row(ui, tr(lang, "Keyword (optional)", "关键字（可选）"), |ui| {
                                text_field(ui, &mut a.keyword);
                            });
                            labeled_row(ui, tr(lang, "Title (English)", "标题（英文）"), |ui| {
                                text_field(ui, &mut a.title_en);
                            });
                            labeled_row(ui, tr(lang, "Title (Chinese)", "标题（中文）"), |ui| {
                                text_field(ui, &mut a.title_zh);
                            });
                            labeled_row(ui, tr(lang, "Program", "程序"), |ui| {
                                text_field(ui, &mut a.program);
                            });
                            labeled_row(ui, tr(lang, "Arguments", "参数"), |ui| {
                                text_field(ui, &mut a.args);
                            });
                            hint(
                                ui,
                                tr(
                                    lang,
                                    "Placeholders: {action_path} (selected file/folder) and {action_path:parent} (its parent folder). Example: -a \"Visual Studio Code\" \"{action_path}\"",
                                    "占位符：{action_path}（所选文件/文件夹）与 {action_path:parent}（所在文件夹）。示例：-a \"Visual Studio Code\" \"{action_path}\"",
                                ),
                            );
                            labeled_row(ui, tr(lang, "Working directory", "工作目录"), |ui| {
                                text_field(ui, &mut a.workdir);
                            });
                            hint(ui, tr(lang, "Empty = the item's parent folder. Supports ~ and placeholders.", "留空表示项目所在文件夹。支持 ~ 与占位符。"));
                            labeled_row(ui, tr(lang, "Options", "选项"), |ui| {
                                ui.checkbox(&mut a.silent, tr(lang, "Silent (background)", "静默运行（后台）"));
                                ui.add_space(10.0);
                                ui.checkbox(&mut a.admin, tr(lang, "Run as administrator", "以管理员身份运行"));
                            });
                        });
                        ui.add_space(10.0);
                    });
            },
        );
    }

    // -----------------------------------------------------------------------------------------
    // Index
    // -----------------------------------------------------------------------------------------

    fn settings_index(&mut self, ui: &mut Ui, lang: Lang) {
        let count = self.index.shared.count();
        let scanning = self.scanning;
        let scan_count = self.scan_count;
        let last_scan_ms = self.last_scan_ms;
        let last_scan_errors = self.last_scan_errors;
        let index_path = AppConfig::index_path();
        let data_dir = AppConfig::data_dir();
        let index_path_display = self.friendly_path(&index_path.to_string_lossy());
        let data_dir_display = self.friendly_path(&data_dir.to_string_lossy());
        let mut add_root = false;
        let mut reset_index = false;
        let mut rebuild = false;
        let mut open_data = false;

        let names_buf = &mut self.settings_excl_names_buf;
        let paths_buf = &mut self.settings_excl_paths_buf;
        let settings = &mut self.settings;

        ScrollArea::vertical()
            .id_salt("settings_index")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 8.0).max(200.0));
                card(ui, Some(tr(lang, "Indexed Locations", "索引位置")), |ui| {
                    let mut remove_root: Option<usize> = None;
                    for i in 0..settings.index.roots.len() {
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 40.0).max(160.0);
                            ui.add(
                                TextEdit::singleline(&mut settings.index.roots[i])
                                    .desired_width(w)
                                    .margin(Margin::symmetric(8, 6)),
                            );
                            if ui.small_button("−").on_hover_text(tr(lang, "Remove", "移除")).clicked() {
                                remove_root = Some(i);
                            }
                        });
                        ui.add_space(3.0);
                    }
                    if let Some(i) = remove_root {
                        settings.index.roots.remove(i);
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "Add Folder…", "添加文件夹…")).clicked() {
                            add_root = true;
                        }
                        if ui.button(tr(lang, "Reset Defaults", "恢复默认")).clicked() {
                            reset_index = true;
                        }
                    });
                    hint(
                        ui,
                        tr(
                            lang,
                            "Folders whose contents are indexed. “~” means your home folder. /Applications and external volumes can be added here.",
                            "要索引内容的文件夹。“~” 表示用户主目录。可在此添加 /Applications 或外接磁盘。",
                        ),
                    );
                });
                if reset_index {
                    settings.index = IndexConfig::default();
                    *names_buf = settings.index.exclude_names.join(", ");
                    *paths_buf = settings.index.exclude_paths.join("\n");
                }
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "Exclusions", "排除规则")), |ui| {
                    labeled_row(ui, tr(lang, "Directory names", "目录名"), |ui| {
                        let resp = text_field(ui, names_buf);
                        if resp.changed() {
                            settings.index.exclude_names = names_buf
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                    });
                    hint(ui, tr(lang, "Skip folders with these names anywhere (comma-separated), e.g. node_modules, target, .git.", "跳过任意位置中名为这些名称的文件夹（英文逗号分隔），例如 node_modules、target、.git。"));
                    labeled_row(ui, tr(lang, "Path prefixes", "路径前缀"), |ui| {
                        let resp = text_area(ui, paths_buf, 3);
                        if resp.changed() {
                            settings.index.exclude_paths = paths_buf
                                .lines()
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                    });
                    hint(ui, tr(lang, "One folder per line; everything beneath it is skipped. Supports ~.", "每行一个文件夹，其下所有内容都会被跳过。支持 ~。"));
                    ui.checkbox(
                        &mut settings.index.index_hidden,
                        tr(lang, "Also index hidden files and folders (names starting with a dot)", "同时索引隐藏文件和文件夹（以点开头的名称）"),
                    );
                });
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "Update Mode", "更新方式")), |ui| {
                    ui.checkbox(
                        &mut settings.index.watch,
                        tr(lang, "Real-time updates with FSEvents (recommended)", "实时更新：FSEvents（推荐）"),
                    );
                    ui.add_space(4.0);
                    labeled_row(ui, tr(lang, "Scheduled rescan", "定时重新扫描"), |ui| {
                        let cur = settings.index.rescan_minutes;
                        let cur_label = match cur {
                            0 => tr(lang, "Never", "从不"),
                            30 => tr(lang, "Every 30 minutes", "每 30 分钟"),
                            60 => tr(lang, "Every hour", "每小时"),
                            240 => tr(lang, "Every 4 hours", "每 4 小时"),
                            _ => tr(lang, "Custom", "自定义"),
                        };
                        egui::ComboBox::from_id_salt("set_rescan")
                            .width(220.0)
                            .selected_text(cur_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut settings.index.rescan_minutes, 0, tr(lang, "Never", "从不"));
                                ui.selectable_value(&mut settings.index.rescan_minutes, 30, tr(lang, "Every 30 minutes", "每 30 分钟"));
                                ui.selectable_value(&mut settings.index.rescan_minutes, 60, tr(lang, "Every hour", "每小时"));
                                ui.selectable_value(&mut settings.index.rescan_minutes, 240, tr(lang, "Every 4 hours", "每 4 小时"));
                            });
                    });
                    hint(
                        ui,
                        tr(
                            lang,
                            "Real-time watching covers local and most SMB volumes. For network shares that do not report changes, add a periodic rescan.",
                            "实时监视适用于本地磁盘和大多数 SMB 共享。若网络位置不推送变更，请同时设置定时重新扫描。",
                        ),
                    );
                });
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "Index Status", "索引状态")), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr(lang, "Indexed items", "已索引项目")).size(13.0).color(theme::TEXT_DIM));
                        ui.label(RichText::new(format_count(count)).size(13.0).color(theme::TEXT).strong());
                        ui.add_space(18.0);
                        ui.label(RichText::new(tr(lang, "Last update", "最近更新")).size(13.0).color(theme::TEXT_DIM));
                        let updated = self.index.shared.data.read().last_updated;
                        ui.label(RichText::new(format_full_datetime(updated)).size(13.0).color(theme::TEXT));
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(if scanning {
                            format!(
                                "{} {} …",
                                tr(lang, "Scanning", "正在扫描"),
                                format_count(scan_count.max(count))
                            )
                        } else if let Some(ms) = last_scan_ms {
                            format!(
                                "{} {:.0} {}{}",
                                tr(lang, "Scan finished in", "扫描耗时"),
                                ms as f64 / 1000.0,
                                tr(lang, "s", "秒"),
                                if last_scan_errors > 0 {
                                    format!(" · {} root(s) unreadable", last_scan_errors)
                                } else {
                                    String::new()
                                }
                            )
                        } else {
                            tr(lang, "Idle", "空闲").to_string()
                        })
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "Rebuild Index", "重建索引")).clicked() {
                            rebuild = true;
                        }
                        if ui.button(tr(lang, "Open Data Folder", "打开数据目录")).clicked() {
                            open_data = true;
                        }
                    });
                    hint(ui, &format!("{}: {}", tr(lang, "Cache file", "缓存文件"), index_path_display));
                    hint(ui, &format!("{}: {}", tr(lang, "Data folder", "数据目录"), data_dir_display));
                });
                ui.add_space(10.0);
            });

        if add_root
            && let Some(dir) = rfd::FileDialog::new()
                .set_title(tr(lang, "Choose a folder to index", "选择要索引的文件夹"))
                .pick_folder()
        {
            let s = dir.to_string_lossy().into_owned();
            if !self.settings.index.roots.contains(&s) {
                self.settings.index.roots.push(s);
            }
        }
        if rebuild {
            self.rebuild_index_now(ui.ctx());
        }
        if open_data {
            let _ = actions::open_path(&AppConfig::data_dir());
        }
    }

    // -----------------------------------------------------------------------------------------
    // Favorites & history
    // -----------------------------------------------------------------------------------------

    fn settings_favorites(&mut self, ui: &mut Ui, lang: Lang) {
        let mut add_fav = false;
        let mut clear_history = false;
        ScrollArea::vertical()
            .id_salt("settings_favorites")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 8.0).max(200.0));
                card(ui, Some(tr(lang, "Favorites", "收藏夹")), |ui| {
                    if self.settings.favorites.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "No favorites yet. Press ⌘D on a search result, or add a folder below.",
                                "还没有收藏。可在搜索结果上按 ⌘D，或在下方添加文件夹。",
                            ))
                            .size(12.5)
                            .color(theme::TEXT_MUTED),
                        );
                        ui.add_space(8.0);
                    }
                    let mut remove: Option<usize> = None;
                    let mut move_up: Option<usize> = None;
                    let mut move_down: Option<usize> = None;
                    let n = self.settings.favorites.len();
                    for (i, fav) in self.settings.favorites.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("★").size(14.0).color(theme::WARN));
                            ui.add(
                                TextEdit::singleline(&mut fav.name)
                                    .hint_text(tr(lang, "Name (optional)", "名称（可选）"))
                                    .desired_width(150.0)
                                    .margin(Margin::symmetric(8, 6)),
                            );
                            let path_w = (ui.available_width() - 120.0).max(140.0);
                            ui.add(
                                TextEdit::singleline(&mut fav.path)
                                    .desired_width(path_w)
                                    .margin(Margin::symmetric(8, 6)),
                            );
                            if ui.add_enabled(i > 0, Button::new("↑").min_size(vec2(26.0, 24.0))).clicked() {
                                move_up = Some(i);
                            }
                            if ui.add_enabled(i + 1 < n, Button::new("↓").min_size(vec2(26.0, 24.0))).clicked() {
                                move_down = Some(i);
                            }
                            if ui.add(Button::new("−").min_size(vec2(26.0, 24.0))).on_hover_text(tr(lang, "Remove", "移除")).clicked() {
                                remove = Some(i);
                            }
                        });
                        ui.add_space(4.0);
                    }
                    if let Some(i) = move_up {
                        self.settings.favorites.swap(i, i - 1);
                    }
                    if let Some(i) = move_down {
                        self.settings.favorites.swap(i, i + 1);
                    }
                    if let Some(i) = remove {
                        self.settings.favorites.remove(i);
                    }
                    ui.add_space(4.0);
                    if ui.button(tr(lang, "Add Folder…", "添加文件夹…")).clicked() {
                        add_fav = true;
                    }
                    hint(
                        ui,
                        tr(
                            lang,
                            "Favorites appear on the welcome screen, in Quick Switch, and in the menu-bar menu. They also rank higher in search results.",
                            "收藏夹会显示在欢迎页、快速切换和菜单栏菜单中，并在搜索结果排序中获得加权。",
                        ),
                    );
                });
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "History", "历史记录")), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}   ·   {}: {}",
                            tr(lang, "Recent items", "最近使用项目"),
                            self.usage.recent_items.len(),
                            tr(lang, "Recent folders", "最近使用的文件夹"),
                            self.usage.folder_history.len(),
                        ))
                        .size(12.5)
                        .color(theme::TEXT_DIM),
                    );
                    ui.add_space(6.0);
                    if ui.button(tr(lang, "Clear History", "清除历史记录")).clicked() {
                        clear_history = true;
                    }
                    hint(
                        ui,
                        tr(
                            lang,
                            "Clearing history resets recent items and Quick Switch suggestions. Usage-based ranking weights are kept.",
                            "清除历史记录会清空最近项目和快速切换建议，但不会重置基于使用次数的排序权重。",
                        ),
                    );
                });
                ui.add_space(10.0);
            });
        if add_fav
            && let Some(dir) = rfd::FileDialog::new()
                .set_title(tr(lang, "Add a folder to Favorites", "添加文件夹到收藏夹"))
                .pick_folder()
        {
            let path = dir.to_string_lossy().into_owned();
            if !self.settings.favorites.iter().any(|f| f.path == path) {
                self.settings.favorites.push(FavoriteConfig {
                    path,
                    name: String::new(),
                });
            }
        }
        if clear_history {
            self.usage.clear_history();
            let _ = self.usage.save(&AppConfig::usage_path());
            self.refresh_quick_items();
            self.set_toast(
                ToastKind::Success,
                tr(lang, "History cleared", "历史记录已清除"),
            );
        }
    }

    // -----------------------------------------------------------------------------------------
    // About
    // -----------------------------------------------------------------------------------------

    fn settings_about(&mut self, ui: &mut Ui, lang: Lang) {
        let mut open_data = false;
        let mut open_config = false;
        ScrollArea::vertical()
            .id_salt("settings_about")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 8.0).max(200.0));
                ui.add_space(4.0);
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                    theme::paint_category_icon_at(ui.painter(), r, Category::App);
                    ui.add_space(6.0);
                    ui.label(RichText::new("ListaryMac").size(24.0).color(theme::TEXT));
                    ui.label(RichText::new(format!("v{}  ·  Rust + egui", APP_VERSION)).size(12.0).color(theme::TEXT_MUTED));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "A native macOS file search launcher that recreates Listary's core workflow: instant search, smart ranking, filters, web search, commands, actions, preview and Quick Switch.",
                            "原生 macOS 文件搜索启动器，重现 Listary 的核心体验：即时搜索、智能排序、过滤器、网络搜索、命令、动作、预览与快速切换。",
                        ))
                        .size(13.0)
                        .color(theme::TEXT_DIM),
                    );
                });
                ui.add_space(14.0);

                card(ui, Some(tr(lang, "Keyboard Shortcuts", "快捷键")), |ui| {
                    let rows: [(&str, &str, &str); 11] = [
                        ("⌥Space", "Open search window / 呼出搜索窗口", "Open the launcher from anywhere"),
                        ("⌥G", "Quick Switch / 快速切换", "Jump the active file dialog to a folder"),
                        ("↑ ↓  ·  ⌃P ⌃N", "Navigate results / 选择结果", "Move through results and Quick Access"),
                        ("↵", "Open / 打开", "Open the selected file, folder, app, web search or command"),
                        ("⌘↵ / ⌃↵", "Open containing folder / 所在文件夹", "Reveal the selected item in Finder"),
                        ("→ / ⌃O / Tab", "Actions menu / 动作菜单", "Open actions (→ works when the text cursor is at the end)"),
                        ("⌥P", "Preview / 预览", "Toggle the preview pane"),
                        ("⌘D", "Favorite / 收藏", "Add or remove the selected item from Favorites"),
                        ("⌘⇧C", "Copy path / 复制路径", "Copy the full path to the clipboard"),
                        ("⌘,", "Settings / 设置", "Open this settings window"),
                        ("esc", "Close / 关闭", "Hide ListaryMac (it keeps running in the menu bar)"),
                    ];
                    for (key, title, desc) in rows {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [128.0, 20.0],
                                Label::new(RichText::new(key).size(12.5).color(theme::ACCENT_TEXT).strong()),
                            );
                            ui.vertical(|ui| {
                                ui.label(RichText::new(title).size(12.5).color(theme::TEXT));
                                ui.label(RichText::new(desc).size(11.0).color(theme::TEXT_MUTED));
                            });
                        });
                        ui.add_space(5.0);
                    }
                });
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "Query Syntax", "搜索语法")), |ui| {
                    for line in [
                        ("folder: report", tr(lang, "Folders only (stackable with other filters)", "只搜索文件夹（可与其他过滤器叠加）")),
                        ("file: notes", tr(lang, "Files only", "只搜索文件")),
                        ("doc: invoice", tr(lang, "Documents: PDF, Office, text, iWork…", "文档：PDF、Office、文本、iWork…")),
                        ("pic: holiday", tr(lang, "Pictures and images", "图片与图像")),
                        ("ext:pdf;docx budget", tr(lang, "Specific extensions", "指定扩展名")),
                        ("\"annual report\" -draft", tr(lang, "Exact phrase, exclusion with -", "精确短语，使用 - 排除")),
                        ("*report*.pdf", tr(lang, "Wildcards * and ?", "通配符 * 与 ?")),
                        ("wx", tr(lang, "Pinyin initials for Chinese names (微信 → wx / weixin)", "中文名称的拼音首字母（微信 → wx / weixin）")),
                        ("g rust", tr(lang, "Web search keywords (g, wiki, b, github…)", "网络搜索关键词（g、wiki、b、github…）")),
                        ("opt", tr(lang, "Built-in commands (opt, terminal, mkdir, touch…)", "内置命令（opt、terminal、mkdir、touch…）")),
                    ] {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [210.0, 20.0],
                                Label::new(RichText::new(line.0).size(12.0).color(theme::ACCENT_TEXT).monospace()),
                            );
                            ui.add(Label::new(RichText::new(line.1).size(12.0).color(theme::TEXT_DIM)).wrap());
                        });
                        ui.add_space(4.0);
                    }
                });
                ui.add_space(12.0);

                card(ui, Some(tr(lang, "Data & Credits", "数据与致谢")), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            tr(lang, "Data folder", "数据目录"),
                            self.friendly_path(&AppConfig::data_dir().to_string_lossy())
                        ))
                        .size(12.0)
                        .color(theme::TEXT_DIM),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr(lang, "Open Data Folder", "打开数据目录")).clicked() {
                            open_data = true;
                        }
                        if ui.button(tr(lang, "Open Config File", "打开配置文件")).clicked() {
                            open_config = true;
                        }
                    });
                    hint(
                        ui,
                        tr(
                            lang,
                            "Inspired by Listary for Windows by Little Carved. This is an independent Rust implementation for macOS and is not affiliated with Listary.",
                            "灵感来自 Bopsoft/Little Carved 的 Windows 软件 Listary。本项目是独立的 macOS Rust 实现，与 Listary 官方无关。",
                        ),
                    );
                });
                ui.add_space(10.0);
            });
        if open_data {
            let _ = actions::open_path(&AppConfig::data_dir());
        }
        if open_config {
            let _ = actions::open_path(&AppConfig::config_path());
        }
    }
}
