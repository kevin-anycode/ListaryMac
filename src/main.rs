//! ListaryMac entry point.

use eframe::egui;
use listary_mac::app::ListaryApp;

fn main() -> eframe::Result {
    // Build-time helper used by scripts/build_app.sh to render the app icon.
    if let Some(pos) = std::env::args().position(|a| a == "--make-icon") {
        let out = std::env::args()
            .nth(pos + 1)
            .unwrap_or_else(|| "assets/AppIcon-1024.png".to_string());
        if let Some(parent) = std::path::Path::new(&out).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match listary_mac::theme::render_app_icon_png(1024) {
            Some(png) => {
                std::fs::write(&out, png).expect("write icon");
                println!("icon written to {out}");
            }
            None => eprintln!("failed to render icon"),
        }
        return Ok(());
    }

    // Print the default configuration (useful as a starting point for config.json).
    if std::env::args().any(|a| a == "--default-config") {
        let cfg = listary_mac::config::AppConfig::default();
        println!(
            "{}",
            serde_json::to_string_pretty(&cfg).expect("serialize defaults")
        );
        return Ok(());
    }

    // CLI search: query the on-disk index without opening the UI.
    if let Some(pos) = std::env::args().position(|a| a == "--search") {
        use listary_mac::search::{SearchContext, search_entries};
        let query = std::env::args().nth(pos + 1).unwrap_or_default();
        let config = listary_mac::config::AppConfig::load();
        let index = listary_mac::index::load_cached(&listary_mac::config::AppConfig::index_path())
            .unwrap_or_default();
        let usage =
            listary_mac::usage::UsageData::load(&listary_mac::config::AppConfig::usage_path());
        let favorites: std::collections::HashSet<String> =
            config.favorites.iter().map(|f| f.path.clone()).collect();
        let fq = listary_mac::query::parse_file_query(&query, &config, false);
        let ctx = SearchContext {
            usage: &usage.stats,
            favorites: &favorites,
            now: listary_mac::model::now_secs(),
        };
        let start = std::time::Instant::now();
        let hits = search_entries(&index.entries, &fq, &ctx, config.general.max_results);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{} entries · {} hits in {:.1} ms",
            index.entries.len(),
            hits.len(),
            ms
        );
        for hit in hits.iter().take(20) {
            println!("{:>8.1}  {}", hit.score, hit.entry.path);
        }
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ListaryMac")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_inner_size([860.0, 580.0])
            .with_position([320.0, 160.0])
            .with_visible(true),
        centered: false,
        ..Default::default()
    };

    eframe::run_native(
        "ListaryMac",
        options,
        Box::new(|cc| Ok(Box::new(ListaryApp::new(cc)))),
    )
}
