//! Tiny inline translation helper: `tr(lang, "English", "中文")`.

use crate::config::Lang;

pub fn tr(lang: Lang, en: &'static str, zh: &'static str) -> &'static str {
    match lang {
        Lang::En => en,
        Lang::Zh => zh,
    }
}

pub fn tr_owned(lang: Lang, en: String, zh: String) -> String {
    match lang {
        Lang::En => en,
        Lang::Zh => zh,
    }
}

/// Render a hotkey string such as `Alt+Space` using macOS symbols (`⌥Space`).
pub fn pretty_hotkey(raw: &str) -> String {
    let mut out = String::new();
    for part in raw.split('+') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        out.push_str(match p.to_lowercase().as_str() {
            "alt" | "option" | "opt" => "⌥",
            "ctrl" | "control" => "⌃",
            "cmd" | "command" | "meta" | "super" => "⌘",
            "shift" => "⇧",
            _ => p,
        });
        if !matches!(
            p.to_lowercase().as_str(),
            "alt"
                | "option"
                | "opt"
                | "ctrl"
                | "control"
                | "cmd"
                | "command"
                | "meta"
                | "super"
                | "shift"
        ) {
            // Key names stay readable as-is (Space, G, F2 …).
        }
    }
    out
}
