//! Visual identity: colours, fonts, custom-painted category icons and the menu-bar icon.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2,
    Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2,
};
use eframe::epaint::Shadow;

use crate::model::Category;

// ---- Palette --------------------------------------------------------------------------------

pub const BG: Color32 = Color32::from_rgb(20, 22, 29);
pub const BG_BAR: Color32 = Color32::from_rgb(26, 29, 38);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(34, 38, 49);
pub const BG_HOVER: Color32 = Color32::from_rgb(39, 44, 57);
pub const BG_INPUT: Color32 = Color32::from_rgb(31, 35, 45);
pub const BORDER: Color32 = Color32::from_rgb(49, 54, 68);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(39, 43, 55);
pub const TEXT: Color32 = Color32::from_rgb(240, 243, 249);
pub const TEXT_DIM: Color32 = Color32::from_rgb(158, 166, 181);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(108, 116, 132);
pub const ACCENT: Color32 = Color32::from_rgb(88, 146, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(44, 61, 97);
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(196, 216, 255);
pub const SUCCESS: Color32 = Color32::from_rgb(74, 206, 148);
pub const WARN: Color32 = Color32::from_rgb(245, 184, 61);
pub const DANGER: Color32 = Color32::from_rgb(245, 108, 108);

pub fn shadow() -> Shadow {
    Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(110),
    }
}

/// Install fonts (SF Pro + Hiragino Sans GB fallback) and base widget styling.
pub fn setup(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let sf_paths = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/HelveticaNeue.ttc",
    ];
    let mut sf_loaded = false;
    for p in sf_paths {
        if let Ok(bytes) = std::fs::read(p) {
            fonts
                .font_data
                .insert("listary-sans".into(), Arc::new(FontData::from_owned(bytes)));
            sf_loaded = true;
            break;
        }
    }

    let cjk_paths = [
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
    ];
    let mut cjk_loaded = false;
    for p in cjk_paths {
        if let Ok(bytes) = std::fs::read(p) {
            fonts
                .font_data
                .insert("listary-cjk".into(), Arc::new(FontData::from_owned(bytes)));
            cjk_loaded = true;
            break;
        }
    }

    if sf_loaded || cjk_loaded {
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            let mut idx = 0;
            if sf_loaded {
                fam.insert(0, "listary-sans".into());
                idx = 1;
            }
            if cjk_loaded {
                fam.insert(idx, "listary-cjk".into());
            }
        }
        if cjk_loaded && let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.push("listary-cjk".into());
        }
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(10.0, 6.0);
        style.spacing.menu_margin = egui::Margin::same(8);
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BG;
        style.visuals.window_fill = BG;
        style.visuals.extreme_bg_color = BG_INPUT;
        style.visuals.faint_bg_color = BG_ELEVATED;
        style.visuals.override_text_color = Some(TEXT);
        style.visuals.window_stroke = Stroke::new(1.0, BORDER);
        style.visuals.window_corner_radius = CornerRadius::same(14);
        style.visuals.menu_corner_radius = CornerRadius::same(10);
        style.visuals.selection.bg_fill = ACCENT_SOFT;
        style.visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        style.visuals.hyperlink_color = ACCENT;
        style.visuals.widgets.noninteractive.bg_fill = BG;
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals.widgets.inactive.bg_fill = BG_INPUT;
        style.visuals.widgets.inactive.weak_bg_fill = BG_INPUT;
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
        style.visuals.widgets.hovered.bg_fill = BG_HOVER;
        style.visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(82, 92, 116));
        style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
        style.visuals.widgets.active.bg_fill = ACCENT_SOFT;
        style.visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
        style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        style.visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals.widgets.active.corner_radius = CornerRadius::same(8);
        style.visuals.widgets.open.bg_fill = BG_ELEVATED;
        style.visuals.widgets.open.weak_bg_fill = BG_ELEVATED;
        style.visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER);
        style.visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals.widgets.open.corner_radius = CornerRadius::same(8);
        style.text_styles.insert(
            egui::TextStyle::Body,
            FontId::new(14.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(14.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            FontId::new(19.0, FontFamily::Proportional),
        );
    });
}

// ---- Category icons -------------------------------------------------------------------------

pub fn category_color(cat: Category) -> Color32 {
    match cat {
        Category::Folder => Color32::from_rgb(246, 187, 66),
        Category::App => Color32::from_rgb(132, 148, 255),
        Category::Document => Color32::from_rgb(86, 160, 255),
        Category::Image => Color32::from_rgb(69, 200, 150),
        Category::Video => Color32::from_rgb(170, 120, 255),
        Category::Audio => Color32::from_rgb(244, 118, 162),
        Category::Code => Color32::from_rgb(64, 202, 210),
        Category::Archive => Color32::from_rgb(245, 154, 84),
        Category::Other => Color32::from_rgb(150, 160, 178),
    }
}

/// Allocate `size`×`size` and paint a rounded category icon; returns the allocated response.
pub fn category_icon(ui: &mut Ui, cat: Category, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_category_icon_at(ui.painter(), rect, cat);
    resp
}

/// Paint a category icon into `rect` (keeps aspect ratio by using the min side).
pub fn paint_category_icon_at(p: &Painter, rect: Rect, cat: Category) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let u = s / 32.0;
    let pt = |x: f32, y: f32| -> Pos2 { pos2(c.x + x * u, c.y + y * u) };

    let col = category_color(cat);
    let bg = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 38);
    let bg_edge = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 72);
    let rr = ((s * 0.27).round() as u8).max(2);
    p.rect_filled(rect, CornerRadius::same(rr), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(rr),
        Stroke::new(1.0, bg_edge),
        egui::StrokeKind::Inside,
    );

    let stroke = Stroke::new((1.9 * u).max(1.2), col);
    let thin = Stroke::new((1.5 * u).max(1.0), col);

    match cat {
        Category::Folder => {
            p.rect_filled(
                Rect::from_min_max(pt(-9.5, -8.0), pt(-0.5, -3.0)),
                CornerRadius::same((2.2 * u).round() as u8),
                col,
            );
            p.rect_filled(
                Rect::from_min_max(pt(-9.5, -5.5), pt(9.5, 8.0)),
                CornerRadius::same((2.6 * u).round() as u8),
                col,
            );
            p.line_segment(
                [pt(-9.5, -1.5), pt(9.5, -1.5)],
                Stroke::new((1.2 * u).max(0.8), bg),
            );
        }
        Category::App => {
            for (dx, dy) in [(-4.3, -4.3), (4.3, -4.3), (-4.3, 4.3), (4.3, 4.3)] {
                let r = Rect::from_center_size(pt(dx, dy), Vec2::splat(6.4 * u));
                p.rect_filled(r, CornerRadius::same((1.9 * u).round() as u8), col);
            }
        }
        Category::Document => {
            let r = Rect::from_min_max(pt(-6.8, -9.5), pt(6.8, 9.5));
            p.rect_filled(r, CornerRadius::same((2.0 * u).round() as u8), col);
            let line_col = BG;
            for y in [-3.5, 0.0, 3.5] {
                p.line_segment(
                    [pt(-3.8, y), pt(3.8, y)],
                    Stroke::new((1.35 * u).max(0.9), line_col),
                );
            }
        }
        Category::Image => {
            let r = Rect::from_min_max(pt(-10.0, -8.5), pt(10.0, 8.5));
            p.rect_filled(
                r,
                CornerRadius::same((2.6 * u).round() as u8),
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 55),
            );
            p.rect_stroke(
                r,
                CornerRadius::same((2.6 * u).round() as u8),
                thin,
                egui::StrokeKind::Inside,
            );
            p.circle_filled(pt(-4.6, -3.6), 2.0 * u, col);
            p.add(Shape::convex_polygon(
                vec![
                    pt(-8.2, 6.0),
                    pt(-1.8, -0.8),
                    pt(2.8, 4.0),
                    pt(5.4, 1.4),
                    pt(8.4, 6.0),
                ],
                col,
                Stroke::NONE,
            ));
        }
        Category::Video => {
            let r = Rect::from_min_max(pt(-10.5, -7.5), pt(10.5, 7.5));
            p.rect_filled(r, CornerRadius::same((3.4 * u).round() as u8), col);
            p.add(Shape::convex_polygon(
                vec![pt(-3.2, -4.0), pt(-3.2, 4.0), pt(4.8, 0.0)],
                BG,
                Stroke::NONE,
            ));
        }
        Category::Audio => {
            p.circle_filled(pt(-4.6, 6.0), 2.8 * u, col);
            p.circle_filled(pt(5.2, 3.6), 2.8 * u, col);
            p.line_segment([pt(-2.1, 5.7), pt(-2.1, -6.0)], stroke);
            p.line_segment([pt(7.7, 3.3), pt(7.7, -8.0)], stroke);
            p.add(Shape::line(
                vec![pt(-2.1, -6.0), pt(7.7, -8.0)],
                Stroke::new((2.6 * u).max(1.4), col),
            ));
        }
        Category::Code => {
            let sw = Stroke::new((2.1 * u).max(1.3), col);
            p.add(Shape::line(
                vec![pt(-3.2, -6.0), pt(-9.0, 0.0), pt(-3.2, 6.0)],
                sw,
            ));
            p.add(Shape::line(
                vec![pt(3.2, -6.0), pt(9.0, 0.0), pt(3.2, 6.0)],
                sw,
            ));
            p.line_segment(
                [pt(2.0, -8.0), pt(-2.0, 8.0)],
                Stroke::new((1.6 * u).max(1.0), col),
            );
        }
        Category::Archive => {
            p.rect_filled(
                Rect::from_min_max(pt(-9.5, -7.8), pt(9.5, -2.2)),
                CornerRadius::same((2.0 * u).round() as u8),
                col,
            );
            p.rect_filled(
                Rect::from_min_max(pt(-8.2, -1.2), pt(8.2, 8.2)),
                CornerRadius::same((2.0 * u).round() as u8),
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 210),
            );
            p.line_segment(
                [pt(0.0, -7.8), pt(0.0, 8.2)],
                Stroke::new((1.5 * u).max(1.0), bg),
            );
            p.line_segment(
                [pt(-2.0, 2.6), pt(2.0, 2.6)],
                Stroke::new((1.8 * u).max(1.0), bg),
            );
        }
        Category::Other => {
            let sw = (1.8 * u).max(1.2);
            let pts = vec![
                pt(-6.5, -9.0),
                pt(2.2, -9.0),
                pt(6.8, -4.4),
                pt(6.8, 9.0),
                pt(-6.5, 9.0),
                pt(-6.5, -9.0),
            ];
            p.add(Shape::line(pts, Stroke::new(sw, col)));
            p.add(Shape::line(
                vec![pt(2.2, -9.0), pt(2.2, -4.4), pt(6.8, -4.4)],
                Stroke::new(sw, col),
            ));
            p.line_segment([pt(-3.0, 1.0), pt(3.3, 1.0)], thin);
            p.line_segment([pt(-3.0, 4.6), pt(3.3, 4.6)], thin);
        }
    }
}

// ---- Menu-bar icon --------------------------------------------------------------------------

/// Generate a monochrome template magnifier icon for the macOS menu bar (black + alpha).
pub fn tray_icon() -> Option<tray_icon::Icon> {
    let size = 40u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let ss = 4;
    for y in 0..size {
        for x in 0..size {
            let mut hits = 0u32;
            for sy in 0..ss {
                for sx in 0..ss {
                    let px = x as f32 + (sx as f32 + 0.5) / ss as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / ss as f32;
                    let ring_c = (18.0f32, 17.0f32);
                    let d_ring = ((px - ring_c.0).powi(2) + (py - ring_c.1).powi(2)).sqrt();
                    let in_ring = (d_ring - 9.2).abs() <= 1.7;
                    // Handle from (24.8, 24.3) to (34.0, 33.5)
                    let (hx, hy) = (24.8f32, 24.3f32);
                    let (dx, dy) = (34.0 - hx, 33.5 - hy);
                    let t =
                        (((px - hx) * dx + (py - hy) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                    let proj_x = hx + t * dx;
                    let proj_y = hy + t * dy;
                    let d_handle = ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt();
                    let in_handle = d_handle <= 2.0;
                    // Stylised "L" stroke inside the lens.
                    let in_l_v = (px - 15.2).abs() <= 1.25 && (13.2..=21.2).contains(&py);
                    let in_l_h = (py - 21.2).abs() <= 1.25 && (13.8..=21.6).contains(&px);
                    if in_ring || in_handle || in_l_v || in_l_h {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let alpha = ((hits as f32 / (ss * ss) as f32) * 255.0).round() as u8;
                let i = ((y * size + x) * 4) as usize;
                rgba[i] = 0;
                rgba[i + 1] = 0;
                rgba[i + 2] = 0;
                rgba[i + 3] = alpha;
            }
        }
    }
    tray_icon::Icon::from_rgba(rgba, size, size).ok()
}

/// Render a 1024×1024 app icon (used by the `icon` helper binary / bundle script).
pub fn render_app_icon_png(size: u32) -> Option<Vec<u8>> {
    // Simple vector-ish raster: dark rounded square, blue gradient glow, white magnifier + "L".
    let mut img = image::RgbaImage::new(size, size);
    let s = size as f32;
    // macOS-style icon grid: the rounded square is inset from the canvas edge.
    let pad = s * 0.085;
    let side = s - 2.0 * pad;
    let radius = side * 0.225;
    let (cx, cy) = (s * 0.5, s * 0.5);
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            // Rounded square SDF
            let qx = (px - cx).abs() - (side * 0.5 - radius);
            let qy = (py - cy).abs() - (side * 0.5 - radius);
            let dist =
                (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            if dist > 1.0 {
                continue;
            }
            // Coordinates normalised to the full canvas so glyph proportions stay unchanged.
            let fx = pad + ((px - pad) / side) * s;
            let fy = pad + ((py - pad) / side) * s;
            let t = (fy / s).clamp(0.0, 1.0);
            let mut r = 24.0 + 14.0 * (1.0 - t);
            let mut g = 32.0 + 38.0 * (1.0 - t);
            let mut b = 58.0 + 104.0 * (1.0 - t);
            // Soft highlight top-left
            let hl = (1.0 - ((fx - s * 0.28).powi(2) + (fy - s * 0.2).powi(2)).sqrt() / (s * 0.65))
                .clamp(0.0, 1.0);
            r += 46.0 * hl;
            g += 64.0 * hl;
            b += 110.0 * hl;

            // Lens ring
            let lx = s * 0.445;
            let ly = s * 0.425;
            let d_ring = ((fx - lx).powi(2) + (fy - ly).powi(2)).sqrt();
            let ring_w = s * 0.052;
            let ring_r = s * 0.185;
            let ring_cov = smooth(ring_w * 0.5 + 1.5 - (d_ring - ring_r).abs());
            // Handle
            let (hx, hy) = (s * 0.595, s * 0.575);
            let (dx, dy) = (s * 0.115, s * 0.115);
            let tt = (((fx - hx) * dx + (fy - hy) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            let dh = ((fx - (hx + tt * dx)).powi(2) + (fy - (hy + tt * dy)).powi(2)).sqrt();
            let handle_cov = smooth(s * 0.04 + 1.5 - dh);
            // Stylised "L" inside the lens.
            let lv = rect_cov(fx, fy, s * 0.405, s * 0.435, s * 0.020, s * 0.090);
            let lh = rect_cov(fx, fy, s * 0.455, s * 0.505, s * 0.070, s * 0.020);
            let white = ring_cov.max(handle_cov).max(lv).max(lh);
            r = r * (1.0 - white) + 246.0 * white;
            g = g * (1.0 - white) + 249.0 * white;
            b = b * (1.0 - white) + 255.0 * white;
            // Edge anti-alias
            let edge = (-dist).clamp(0.0, 1.0);
            img.put_pixel(
                x,
                y,
                image::Rgba([
                    r.clamp(0.0, 255.0) as u8,
                    g.clamp(0.0, 255.0) as u8,
                    b.clamp(0.0, 255.0) as u8,
                    (255.0 * edge) as u8,
                ]),
            );
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

fn smooth(d: f32) -> f32 {
    d.clamp(0.0, 1.0)
}

fn rect_cov(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32) -> f32 {
    let dx = (x - cx).abs() - hw;
    let dy = (y - cy).abs() - hh;
    let d = dx.max(dy);
    (0.5 - d).clamp(0.0, 1.0) * 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_has_alpha() {
        let icon = tray_icon();
        assert!(icon.is_some());
    }

    #[test]
    fn app_icon_renders() {
        let png = render_app_icon_png(64).unwrap();
        assert!(png.len() > 100);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    }
}
