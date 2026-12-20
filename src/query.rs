//! Query language: filters (`folder:`, `doc:` …), web-search keywords (`g`, `wiki` …),
//! commands (`opt`, custom commands) and plain file queries.

use std::collections::HashSet;

use crate::config::{AppConfig, Lang, expand_tilde};

/// Restriction on the kind of entries returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KindFilter {
    #[default]
    Any,
    Folder,
    File,
    App,
    /// Two incompatible filters were combined, so nothing can match.
    Impossible,
}

impl KindFilter {
    fn intersect(self, other: KindFilter) -> KindFilter {
        match (self, other) {
            (KindFilter::Any, x) | (x, KindFilter::Any) => x,
            (a, b) if a == b => a,
            _ => KindFilter::Impossible,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryTerm {
    /// The term without quotes or a leading minus.
    pub raw: String,
    /// Lower-cased text used for matching.
    pub lower: String,
    pub negated: bool,
    pub wildcard: bool,
    pub phrase: bool,
}

impl QueryTerm {
    pub fn is_positive(&self) -> bool {
        !self.negated
    }
}

/// A parsed plain file query.
#[derive(Clone, Debug, Default)]
pub struct FileQuery {
    pub raw: String,
    pub terms: Vec<QueryTerm>,
    /// Filter keywords that were applied (e.g. `folder`, `doc`, `ext`).
    pub filters: Vec<String>,
    pub kind: KindFilter,
    /// `None` = no extension restriction, `Some(set)` = entry must be a file with one of these
    /// extensions. An empty set matches nothing.
    pub exts: Option<HashSet<String>>,
    /// Each inner vector is an OR group of absolute folder paths; every group must match.
    pub scope_groups: Vec<Vec<String>>,
    /// Set while the launcher is in Quick Switch mode.
    pub quick_switch: bool,
}

impl FileQuery {
    pub fn positive_terms(&self) -> impl Iterator<Item = &QueryTerm> {
        self.terms.iter().filter(|t| t.is_positive())
    }

    pub fn has_positive_terms(&self) -> bool {
        self.terms.iter().any(|t| t.is_positive())
    }

    pub fn has_filter(&self, keyword: &str) -> bool {
        self.filters.iter().any(|f| f == keyword)
    }

    pub fn accepts_kind(&self, kind: crate::model::EntryKind) -> bool {
        use crate::model::EntryKind;
        match self.kind {
            KindFilter::Any => true,
            KindFilter::Folder => kind == EntryKind::Dir,
            KindFilter::File => kind == EntryKind::File,
            KindFilter::App => kind == EntryKind::App,
            KindFilter::Impossible => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WebPlan {
    pub index: usize,
    pub keyword: String,
    pub title_en: String,
    pub title_zh: String,
    pub url_template: String,
    /// Text typed after the keyword.
    pub query: String,
    /// Final URL with the query interpolated and percent-encoded.
    pub url: String,
}

impl WebPlan {
    pub fn title(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh if !self.title_zh.trim().is_empty() => &self.title_zh,
            _ if !self.title_en.trim().is_empty() => &self.title_en,
            Lang::Zh => &self.title_zh,
            Lang::En => &self.title_en,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinCommand {
    Options,
    Terminal,
    Mkdir,
    Touch,
    Hosts,
    Sleep,
    Lock,
}

impl BuiltinCommand {
    pub fn title(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (BuiltinCommand::Options, Lang::Zh) => "Listary 选项",
            (BuiltinCommand::Options, Lang::En) => "Listary Options",
            (BuiltinCommand::Terminal, Lang::Zh) => "终端",
            (BuiltinCommand::Terminal, Lang::En) => "Terminal",
            (BuiltinCommand::Mkdir, Lang::Zh) => "新建文件夹",
            (BuiltinCommand::Mkdir, Lang::En) => "Create Folder",
            (BuiltinCommand::Touch, Lang::Zh) => "新建文件",
            (BuiltinCommand::Touch, Lang::En) => "Create File",
            (BuiltinCommand::Hosts, Lang::Zh) => "编辑 Hosts",
            (BuiltinCommand::Hosts, Lang::En) => "Edit Hosts",
            (BuiltinCommand::Sleep, Lang::Zh) => "睡眠",
            (BuiltinCommand::Sleep, Lang::En) => "Sleep",
            (BuiltinCommand::Lock, Lang::Zh) => "锁定屏幕",
            (BuiltinCommand::Lock, Lang::En) => "Lock Screen",
        }
    }

    pub fn description(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (BuiltinCommand::Options, Lang::Zh) => "打开 ListaryMac 设置",
            (BuiltinCommand::Options, Lang::En) => "Open ListaryMac Settings",
            (BuiltinCommand::Terminal, Lang::Zh) => "在当前文件夹打开“终端”",
            (BuiltinCommand::Terminal, Lang::En) => "Open Terminal in the current folder",
            (BuiltinCommand::Mkdir, Lang::Zh) => "新建文件夹：mkdir <名称>",
            (BuiltinCommand::Mkdir, Lang::En) => "Create a folder: mkdir <name>",
            (BuiltinCommand::Touch, Lang::Zh) => "新建空文件：touch <名称>",
            (BuiltinCommand::Touch, Lang::En) => "Create an empty file: touch <name>",
            (BuiltinCommand::Hosts, Lang::Zh) => "用默认编辑器打开 /etc/hosts",
            (BuiltinCommand::Hosts, Lang::En) => "Open /etc/hosts in the default editor",
            (BuiltinCommand::Sleep, Lang::Zh) => "让 Mac 进入睡眠",
            (BuiltinCommand::Sleep, Lang::En) => "Put the Mac to sleep",
            (BuiltinCommand::Lock, Lang::Zh) => "关闭显示器并锁定屏幕",
            (BuiltinCommand::Lock, Lang::En) => "Turn off the display and lock the screen",
        }
    }
}

pub fn builtin_by_keyword(keyword: &str) -> Option<BuiltinCommand> {
    match keyword {
        "opt" => Some(BuiltinCommand::Options),
        "terminal" | "cmd" => Some(BuiltinCommand::Terminal),
        "mkdir" => Some(BuiltinCommand::Mkdir),
        "touch" => Some(BuiltinCommand::Touch),
        "hosts" => Some(BuiltinCommand::Hosts),
        "sleep" => Some(BuiltinCommand::Sleep),
        "lock" => Some(BuiltinCommand::Lock),
        _ => None,
    }
}

/// Built-in commands shown in settings / help.
pub const BUILTIN_COMMANDS: &[(&str, BuiltinCommand)] = &[
    ("opt", BuiltinCommand::Options),
    ("terminal", BuiltinCommand::Terminal),
    ("mkdir", BuiltinCommand::Mkdir),
    ("touch", BuiltinCommand::Touch),
    ("hosts", BuiltinCommand::Hosts),
    ("sleep", BuiltinCommand::Sleep),
    ("lock", BuiltinCommand::Lock),
];

#[derive(Clone, Debug)]
pub enum CommandSource {
    Builtin(BuiltinCommand),
    Custom(usize),
}

#[derive(Clone, Debug)]
pub struct CommandPlan {
    pub source: CommandSource,
    pub keyword: String,
    /// Text typed after the keyword.
    pub query: String,
}

#[derive(Clone, Debug)]
pub enum QueryPlan {
    /// Empty query: show favourites, recents and quick links instead of search results.
    Idle,
    Files(FileQuery),
    Web(WebPlan),
    Command(CommandPlan),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub text: String,
    pub negated: bool,
    pub phrase: bool,
}

/// Split a query into tokens, honouring double quotes and a leading `-` for exclusions.
pub fn tokenize(input: &str) -> Vec<Token> {
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut out = Vec::new();

    while i < n {
        while i < n && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= n {
            break;
        }

        let mut negated = false;
        if chars[i] == '-' && i + 1 < n && !chars[i + 1].is_whitespace() {
            negated = true;
            i += 1;
        }

        let mut phrase = false;
        let mut text = String::new();
        if i < n && chars[i] == '"' {
            phrase = true;
            i += 1;
            while i < n && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < n && chars[i + 1] == '"' {
                    text.push('"');
                    i += 2;
                } else {
                    text.push(chars[i]);
                    i += 1;
                }
            }
            if i < n && chars[i] == '"' {
                i += 1;
            }
            // Anything glued to the closing quote is appended to the phrase.
            while i < n && !chars[i].is_whitespace() {
                text.push(chars[i]);
                i += 1;
            }
        } else {
            while i < n && !chars[i].is_whitespace() {
                text.push(chars[i]);
                i += 1;
            }
        }

        if !text.is_empty() {
            out.push(Token {
                text,
                negated,
                phrase,
            });
        }
    }
    out
}

fn make_term(raw: &str, negated: bool, phrase: bool) -> Option<QueryTerm> {
    let lower = raw.to_lowercase();
    if lower.is_empty() {
        return None;
    }
    let wildcard = !phrase && (lower.contains('*') || lower.contains('?'));
    Some(QueryTerm {
        raw: raw.to_string(),
        lower,
        negated,
        wildcard,
        phrase,
    })
}

fn apply_exts(fq: &mut FileQuery, exts: impl IntoIterator<Item = String>) {
    let incoming: HashSet<String> = exts
        .into_iter()
        .map(|e| e.trim().trim_start_matches('.').to_lowercase())
        .filter(|e| !e.is_empty())
        .collect();
    fq.exts = Some(match fq.exts.take() {
        Some(existing) => existing.intersection(&incoming).cloned().collect(),
        None => incoming,
    });
}

fn parse_ext_list(text: &str) -> Vec<String> {
    text.split([';', ',', '|'])
        .map(|e| e.trim().trim_start_matches('.').to_lowercase())
        .filter(|e| !e.is_empty())
        .collect()
}

fn apply_filter_keyword(fq: &mut FileQuery, keyword: &str, config: &AppConfig) -> bool {
    let Some(filter) = config.filter_by_keyword(keyword) else {
        return false;
    };
    use crate::config::FilterTarget;
    match filter.target {
        FilterTarget::Any => {}
        FilterTarget::Folder => fq.kind = fq.kind.intersect(KindFilter::Folder),
        FilterTarget::File => fq.kind = fq.kind.intersect(KindFilter::File),
        FilterTarget::App => fq.kind = fq.kind.intersect(KindFilter::App),
        FilterTarget::Extensions => apply_exts(fq, filter.extensions.iter().cloned()),
    }
    if !filter.scope.is_empty() {
        let paths: Vec<String> = filter
            .scope
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| {
                let p = expand_tilde(s).to_string_lossy().into_owned();
                let trimmed = p.trim_end_matches('/');
                if trimmed.is_empty() {
                    "/".to_string()
                } else {
                    trimmed.to_string()
                }
            })
            .collect();
        if !paths.is_empty() {
            fq.scope_groups.push(paths);
        }
    }
    if !filter.extra_query.trim().is_empty() {
        for tok in tokenize(&filter.extra_query) {
            if let Some(term) = make_term(&tok.text, tok.negated, tok.phrase) {
                fq.terms.push(term);
            }
        }
    }
    fq.filters.push(keyword.to_string());
    true
}

/// Parse a file-search query without classifying web searches / commands.
pub fn parse_file_query(raw: &str, config: &AppConfig, quick_switch: bool) -> FileQuery {
    let mut fq = FileQuery {
        raw: raw.to_string(),
        quick_switch,
        ..Default::default()
    };
    if quick_switch {
        fq.kind = KindFilter::Folder;
    }

    for tok in tokenize(raw) {
        let lower = tok.text.to_lowercase();
        if !tok.negated && !tok.phrase {
            if let Some(rest) = lower.strip_prefix("ext:")
                && !rest.is_empty()
            {
                apply_exts(&mut fq, parse_ext_list(rest));
                fq.filters.push("ext".into());
                continue;
            }
            if let Some(keyword) = lower.strip_suffix(':')
                && !keyword.is_empty()
                && apply_filter_keyword(&mut fq, keyword, config)
            {
                continue;
            }
        }
        if let Some(term) = make_term(&tok.text, tok.negated, tok.phrase) {
            fq.terms.push(term);
        }
    }
    fq
}

/// Classify a raw query into Idle / Files / Web / Command.
///
/// Web keywords and commands are only activated when typed as the entire first word, matching
/// Listary's behaviour (`g space query`, `opt`). Quick Switch mode always searches folders.
pub fn analyze_query(raw: &str, config: &AppConfig, quick_switch: bool) -> QueryPlan {
    if quick_switch {
        return QueryPlan::Files(parse_file_query(raw, config, true));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return QueryPlan::Idle;
    }

    let split_at = trimmed.find(char::is_whitespace);
    let (first, rest) = match split_at {
        Some(idx) => (&trimmed[..idx], trimmed[idx..].trim_start()),
        None => (trimmed, ""),
    };
    let keyword = first.to_lowercase();

    // 1. User-defined commands.
    if let Some(idx) = config
        .commands
        .iter()
        .position(|c| c.enabled && !c.keyword.is_empty() && c.keyword == keyword)
    {
        return QueryPlan::Command(CommandPlan {
            source: CommandSource::Custom(idx),
            keyword,
            query: rest.to_string(),
        });
    }

    // 2. Built-in commands.
    if let Some(cmd) = builtin_by_keyword(&keyword) {
        return QueryPlan::Command(CommandPlan {
            source: CommandSource::Builtin(cmd),
            keyword,
            query: rest.to_string(),
        });
    }

    // 3. Web searches.
    if let Some((idx, web)) = config
        .web_searches
        .iter()
        .enumerate()
        .find(|(_, w)| w.enabled && !w.keyword.is_empty() && w.keyword == keyword)
    {
        let url = web_url(&web.url_template, rest);
        return QueryPlan::Web(WebPlan {
            index: idx,
            keyword,
            title_en: web.title_en.clone(),
            title_zh: web.title_zh.clone(),
            url_template: web.url_template.clone(),
            query: rest.to_string(),
            url,
        });
    }

    // 4. Plain file search (possibly with filters).
    QueryPlan::Files(parse_file_query(raw, config, false))
}

/// Add or remove a filter keyword token (`folder:`, `doc:` …) from a raw query.
pub fn toggle_filter_token(raw: &str, keyword: &str, add: bool) -> String {
    if add {
        let trimmed = raw.trim_end();
        if trimmed.is_empty() {
            format!("{keyword}: ")
        } else {
            format!("{trimmed} {keyword}: ")
        }
    } else {
        let target = format!("{keyword}:");
        let mut out = String::new();
        for tok in tokenize(raw) {
            if !tok.negated && !tok.phrase && tok.text.to_lowercase() == target {
                continue;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            if tok.negated {
                out.push('-');
            }
            if tok.phrase || tok.text.chars().any(char::is_whitespace) {
                out.push('"');
                out.push_str(&tok.text.replace('"', "\\\""));
                out.push('"');
            } else {
                out.push_str(&tok.text);
            }
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out
    }
}

/// Interpolate `{query}` in a URL template, percent-encoding the query.
pub fn web_url(template: &str, query: &str) -> String {
    if template.contains("{query}") {
        template.replace("{query}", &percent_encode(query))
    } else {
        template.to_string()
    }
}

/// RFC 3986 percent-encoding for UTF-8 query values.
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            out.push('%');
            out.push_str(&format!("{:02X}", b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    #[test]
    fn tokenizer_quotes_and_negation() {
        let toks = tokenize(r#"report -draft "annual report" -"old stuff""#);
        assert_eq!(toks.len(), 4);
        assert_eq!(toks[0].text, "report");
        assert!(toks[1].negated);
        assert!(toks[2].phrase);
        assert_eq!(toks[2].text, "annual report");
        assert!(toks[3].negated);
        assert_eq!(toks[3].text, "old stuff");
    }

    #[test]
    fn filters_apply() {
        let cfg = AppConfig::default();
        let fq = parse_file_query("sales report folder:", &cfg, false);
        assert_eq!(fq.kind, KindFilter::Folder);
        assert_eq!(fq.terms.len(), 2);
        assert!(fq.has_filter("folder"));
        let fq = parse_file_query("budget doc:", &cfg, false);
        assert!(fq.exts.as_ref().unwrap().contains("pdf"));
        assert!(fq.exts.as_ref().unwrap().contains("xlsx"));
        let fq = parse_file_query("x ext:pdf;docx", &cfg, false);
        assert_eq!(fq.exts.as_ref().unwrap().len(), 2);
        assert!(!fq.exts.as_ref().unwrap().contains("xlsx"));
        let fq = parse_file_query("a folder: file:", &cfg, false);
        assert_eq!(fq.kind, KindFilter::Impossible);
    }

    #[test]
    fn quick_switch_forces_folders() {
        let cfg = AppConfig::default();
        let fq = parse_file_query("reports", &cfg, true);
        assert_eq!(fq.kind, KindFilter::Folder);
        let plan = analyze_query("g cats", &cfg, true);
        assert!(matches!(plan, QueryPlan::Files(_)));
    }

    #[test]
    fn web_and_commands() {
        let mut cfg = AppConfig::default();
        cfg.commands.push(crate::config::CommandConfig {
            enabled: true,
            keyword: "code".into(),
            title_en: "Code".into(),
            title_zh: "Code".into(),
            program: "code".into(),
            args: "{query}".into(),
            workdir: String::new(),
            silent: false,
            admin: false,
        });
        match analyze_query("g rust lang", &cfg, false) {
            QueryPlan::Web(w) => {
                assert_eq!(w.query, "rust lang");
                assert_eq!(w.url, "https://www.google.com/search?q=rust%20lang");
            }
            other => panic!("expected web, got {other:?}"),
        }
        assert!(matches!(analyze_query("g", &cfg, false), QueryPlan::Web(_)));
        assert!(matches!(
            analyze_query("gitlab", &cfg, false),
            QueryPlan::Files(_)
        ));
        match analyze_query("code src/main.rs", &cfg, false) {
            QueryPlan::Command(c) => {
                assert_eq!(c.query, "src/main.rs");
                assert!(matches!(c.source, CommandSource::Custom(0)));
            }
            other => panic!("expected custom command, got {other:?}"),
        }
        match analyze_query("opt", &cfg, false) {
            QueryPlan::Command(c) => {
                assert!(matches!(
                    c.source,
                    CommandSource::Builtin(BuiltinCommand::Options)
                ))
            }
            other => panic!("expected builtin, got {other:?}"),
        }
        assert!(matches!(analyze_query("   ", &cfg, false), QueryPlan::Idle));
        assert!(matches!(
            analyze_query("doc: report", &cfg, false),
            QueryPlan::Files(_)
        ));
    }

    #[test]
    fn filter_chip_toggle_roundtrip() {
        let q = toggle_filter_token("", "folder", true);
        assert_eq!(q, "folder: ");
        let q = toggle_filter_token("report", "doc", true);
        assert_eq!(q, "report doc: ");
        let q = toggle_filter_token(&q, "doc", false);
        assert_eq!(q, "report ");
        let q = toggle_filter_token("folder: \"annual report\"", "folder", false);
        assert_eq!(q, "\"annual report\" ");
        let fq = parse_file_query("folder: report", &AppConfig::default(), false);
        assert!(fq.has_filter("folder"));
    }

    #[test]
    fn percent_encoding_works() {
        assert_eq!(
            percent_encode("a b&c/中文"),
            "a%20b%26c%2F%E4%B8%AD%E6%96%87"
        );
    }
}
