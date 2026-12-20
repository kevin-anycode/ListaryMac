//! In-memory search engine: fuzzy matching, acronyms, CJK pinyin, filters, exclusions and
//! habit-based ranking. Designed to scan hundreds of thousands of entries in a few milliseconds.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::model::{EntryKind, FileEntry, acronym_info};
use crate::query::{FileQuery, QueryTerm};
use crate::usage::UsageStat;

/// One result row. Carries a clone of the entry and highlight ranges in the *file name*
/// (character indices, half-open).
#[derive(Clone, Debug)]
pub struct SearchHit {
    pub entry: FileEntry,
    pub score: f32,
    pub highlights: Vec<(usize, usize)>,
}

/// Per-request ranking context.
pub struct SearchContext<'a> {
    pub usage: &'a HashMap<String, UsageStat>,
    pub favorites: &'a HashSet<String>,
    pub now: i64,
}

#[derive(Debug)]
struct TermMatch {
    score: f32,
    highlights: Vec<(usize, usize)>,
    from_name: bool,
}

struct Candidate {
    idx: usize,
    score: f32,
    highlights: Vec<(usize, usize)>,
}

/// Search `entries` and return up to `limit` hits ordered by relevance.
pub fn search_entries(
    entries: &[FileEntry],
    fq: &FileQuery,
    ctx: &SearchContext<'_>,
    limit: usize,
) -> Vec<SearchHit> {
    if limit == 0 {
        return Vec::new();
    }
    let scope_groups: Vec<Vec<String>> = fq
        .scope_groups
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|s| s.trim().trim_end_matches('/').to_lowercase())
                .filter(|s| !s.is_empty() || s == "/")
                .collect()
        })
        .filter(|g: &Vec<String>| !g.is_empty())
        .collect();

    let positives: Vec<&QueryTerm> = fq.terms.iter().filter(|t| t.is_positive()).collect();
    let negatives: Vec<&QueryTerm> = fq.terms.iter().filter(|t| !t.is_positive()).collect();

    let mut candidates: Vec<Candidate> = Vec::new();

    for (idx, entry) in entries.iter().enumerate() {
        if !passes_filters(entry, fq, &scope_groups) {
            continue;
        }

        let mut score = 0.0f32;
        let mut highlights: Vec<(usize, usize)> = Vec::new();
        let mut all_from_name = true;
        let mut ok = true;

        for term in &positives {
            match match_term(term, entry) {
                Some(m) => {
                    score += m.score;
                    if !m.from_name {
                        all_from_name = false;
                    } else if !m.highlights.is_empty() {
                        highlights.extend_from_slice(&m.highlights);
                    }
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }

        if negatives.iter().any(|t| match_term(t, entry).is_some()) {
            continue;
        }

        // ---- ranking boosts -------------------------------------------------------------
        if !positives.is_empty() && all_from_name {
            score += 180.0;
        }
        if let Some(first) = positives.first()
            && positives.len() == 1
            && !first.wildcard
            && !first.phrase
            && entry.name_lower() == first.lower
        {
            score += 420.0;
        }
        match entry.kind {
            EntryKind::App => score += 110.0,
            EntryKind::Dir => score += 8.0,
            EntryKind::File => {}
        }
        score -= entry.depth.min(24) as f32 * 5.0;

        if ctx.favorites.contains(entry.path.as_ref()) {
            score += 480.0;
        }
        if let Some(stat) = ctx.usage.get(entry.path.as_ref()) {
            score += ((1.0 + stat.count as f32).ln()) * 90.0;
            if stat.last_used > 0 {
                let age_days = ((ctx.now - stat.last_used).max(0) as f32) / 86_400.0;
                score += 95.0 * (-age_days / 14.0).exp();
            }
        }

        if !highlights.is_empty() {
            highlights = merge_highlights(highlights, entry.name().chars().count());
        }

        candidates.push(Candidate {
            idx,
            score,
            highlights,
        });
    }

    candidates.sort_unstable_by(|a, b| {
        b.score.total_cmp(&a.score).then_with(|| {
            let ea = &entries[a.idx];
            let eb = &entries[b.idx];
            let by_len = ea.name().chars().count().cmp(&eb.name().chars().count());
            if by_len != Ordering::Equal {
                return by_len;
            }
            ea.depth.cmp(&eb.depth).then_with(|| ea.path.cmp(&eb.path))
        })
    });
    candidates.truncate(limit);

    candidates
        .into_iter()
        .map(|c| SearchHit {
            entry: entries[c.idx].clone(),
            score: c.score,
            highlights: c.highlights,
        })
        .collect()
}

fn passes_filters(entry: &FileEntry, fq: &FileQuery, scope_groups: &[Vec<String>]) -> bool {
    if !fq.accepts_kind(entry.kind) {
        return false;
    }
    if let Some(exts) = &fq.exts
        && (exts.is_empty() || entry.kind != EntryKind::File || !exts.contains(&entry.ext))
    {
        return false;
    }
    for group in scope_groups {
        if !group
            .iter()
            .any(|scope| path_in_scope(entry.path_lower.as_str(), scope))
        {
            return false;
        }
    }
    true
}

/// Case-insensitive prefix check on a lower-cased path with a component boundary.
fn path_in_scope(path_lower: &str, scope_lower: &str) -> bool {
    let scope = scope_lower.trim_end_matches('/');
    if scope.is_empty() {
        return true; // "/"
    }
    if path_lower == scope {
        return true;
    }
    match path_lower.strip_prefix(scope) {
        Some(rest) => rest.starts_with('/'),
        None => false,
    }
}

// ---------------------------------------------------------------------------------------------
// Term matching
// ---------------------------------------------------------------------------------------------

fn match_term(term: &QueryTerm, entry: &FileEntry) -> Option<TermMatch> {
    let name = entry.name();
    let lower = entry.name_lower();
    if let Some((score, highlights)) = name_match(entry, name, lower, term) {
        return Some(TermMatch {
            score,
            highlights,
            from_name: true,
        });
    }
    path_match(entry, term).map(|score| TermMatch {
        score,
        highlights: Vec::new(),
        from_name: false,
    })
}

fn name_match(
    entry: &FileEntry,
    name: &str,
    lower: &str,
    term: &QueryTerm,
) -> Option<(f32, Vec<(usize, usize)>)> {
    let t = term.lower.as_str();
    if t.is_empty() {
        return None;
    }
    let term_chars = t.chars().count();

    if term.wildcard {
        if wildcard_match(t, lower) {
            let prefix = literal_prefix(t);
            let prefix_chars = prefix.chars().count().min(16) as f32;
            return Some((540.0 + prefix_chars * 4.0, Vec::new()));
        }
        return None;
    }

    if lower == t {
        return Some((1400.0, vec![(0, term_chars)]));
    }
    if lower.starts_with(t) {
        let diff = lower.chars().count().saturating_sub(term_chars) as f32;
        return Some(((1010.0 - diff * 1.1).max(860.0), vec![(0, term_chars)]));
    }

    let mut best: Option<(f32, Vec<(usize, usize)>)> = None;
    let mut consider = |score: f32, hl: Vec<(usize, usize)>| {
        if score > best.as_ref().map(|b| b.0).unwrap_or(f32::MIN) {
            best = Some((score, hl));
        }
    };

    // 1. Word-boundary acronyms: "vnd" -> "Video Note Demo", "lm" -> "ListaryMac".
    // The acronym is precomputed on the entry, so the common non-match path is allocation-free.
    if term_chars >= 2 && !entry.acronym.is_empty() {
        let acro_len = entry.acronym.len(); // ASCII-only acronym: bytes == chars
        if entry.acronym == t {
            let (_, positions) = acronym_info(name);
            let hl = positions.iter().map(|&p| (p, p + 1)).collect();
            consider(900.0 + (term_chars as f32).min(8.0) * 6.0, hl);
        } else if entry.acronym.starts_with(t) {
            let (_, positions) = acronym_info(name);
            let hl = positions
                .iter()
                .take(term_chars)
                .map(|&p| (p, p + 1))
                .collect();
            consider(840.0 - (acro_len - term_chars) as f32 * 2.0, hl);
        }
    }

    // 2. Substring, preferring occurrences at word boundaries.
    if !t.is_empty() {
        let mut best_sub: Option<(f32, usize, usize)> = None; // score, start_char, end_char
        for (pos, _) in lower.match_indices(t) {
            let start = lower[..pos].chars().count();
            let end = start + term_chars;
            let boundary = is_word_start(name, lower, pos);
            let score = if boundary {
                800.0 - (start as f32 * 1.3).min(160.0)
            } else {
                690.0 - (start as f32 * 1.0).min(180.0) - (term_chars as f32 * 0.25)
            };
            if best_sub.map(|b| score > b.0).unwrap_or(true) {
                best_sub = Some((score, start, end));
            }
            // Early exit: a boundary match near the start is hard to beat.
            if boundary && start <= 2 {
                break;
            }
        }
        if let Some((score, start, end)) = best_sub {
            consider(score, vec![(start, end)]);
        }
    }

    // 3. Extension match (query "pdf" finds all PDF files).
    if entry.kind == EntryKind::File && !entry.ext.is_empty() && entry.ext == t {
        let hl = name
            .rfind('.')
            .map(|dot| {
                let start = name[..dot].chars().count() + 1;
                vec![(start, start + name[dot + 1..].chars().count())]
            })
            .unwrap_or_default();
        consider(470.0, hl);
    }

    // 4. CJK pinyin: full pinyin ("weixin") and initials ("wx").
    if !entry.pinyin.is_empty() {
        let initials = &entry.pinyin_initials;
        let full = &entry.pinyin;
        if initials == t {
            consider(770.0, Vec::new());
        } else if initials.starts_with(t) {
            consider(
                735.0 - (initials.chars().count() - term_chars) as f32 * 1.5,
                Vec::new(),
            );
        } else if initials.contains(t) {
            consider(600.0, Vec::new());
        }

        if full == t {
            consider(750.0, Vec::new());
        } else if full.starts_with(t) {
            consider(
                715.0 - (full.chars().count() - term_chars) as f32 * 0.8,
                Vec::new(),
            );
        } else if full.contains(t) {
            consider(590.0, Vec::new());
        } else if term_chars >= 2
            && let Some((score, _)) = fuzzy_subsequence(full, full, t)
        {
            consider(score * 0.8, Vec::new());
        }
    }

    // 5. Fuzzy subsequence ("lstry" -> "Listary").
    if term_chars >= 2
        && let Some((score, hl)) = fuzzy_subsequence(lower, name, t)
    {
        consider(score, hl);
    }

    best
}

/// Match a term against the folder part of the entry's path *below its indexed root* (and the
/// relative path for terms containing `/`).
///
/// Only folders below the indexed root are considered, so indexing `~` does not make every result
/// match "Users" or the user's login name. Substring matches must start at a word/number boundary.
fn path_match(entry: &FileEntry, term: &QueryTerm) -> Option<f32> {
    let t = term.lower.as_str();
    if t.is_empty() {
        return None;
    }
    let full = entry.path_lower.as_str();
    let start = (entry.root_start as usize).min(full.len());
    let rel = &full[start..];

    if term.wildcard {
        return if wildcard_match(t, rel) {
            Some(300.0)
        } else {
            None
        };
    }

    let term_chars = t.chars().count();

    if t.contains('/') {
        // Explicit path fragment: "projects/listary".
        if let Some(pos) = rel.find(t) {
            let cpos = rel[..pos].chars().count() as f32;
            return Some((390.0 - (cpos * 0.5).min(120.0)).max(240.0));
        }
        return None;
    }

    let dir_end = (entry.name_lower_start as usize)
        .saturating_sub(start)
        .min(rel.len());
    let dir_lower = rel[..dir_end].trim_matches('/');
    // Fast rejection: a segment match implies the directory substring exists.
    if dir_lower.is_empty() || !dir_lower.contains(t) {
        return None;
    }

    let mut best: Option<f32> = None;
    for seg in dir_lower.split('/') {
        if seg.is_empty() {
            continue;
        }
        let score = if seg == t {
            Some(430.0)
        } else if seg.starts_with(t) {
            let extra = seg.chars().count().saturating_sub(term_chars) as f32;
            Some((395.0 - extra.min(120.0) * 0.8).max(300.0))
        } else {
            let mut found = None;
            for (pos, _) in seg.match_indices(t) {
                if lower_boundary_at(seg, pos) {
                    let cpos = seg[..pos].chars().count() as f32;
                    found = Some((330.0 - (cpos * 0.8).min(100.0)).max(220.0));
                    break;
                }
            }
            found
        };
        if let Some(s) = score {
            best = Some(best.map_or(s, |b: f32| b.max(s)));
        }
    }
    best
}

/// Whether byte position `pos` in a lower-cased path segment starts a word ("my-project", "v2").
#[inline]
fn lower_boundary_at(seg: &str, pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    let Some(prev) = seg[..pos].chars().next_back() else {
        return true;
    };
    let Some(cur) = seg[pos..].chars().next() else {
        return false;
    };
    if !prev.is_alphanumeric() {
        return true;
    }
    prev.is_numeric() != cur.is_numeric()
}

// ---------------------------------------------------------------------------------------------
// Fuzzy / acronyms / wildcards
// ---------------------------------------------------------------------------------------------

/// Fuzzy subsequence match. Returns a score in roughly 140..=600 and highlight ranges mapped to
/// character indices of `orig` (which must have the same character count as `text`).
pub fn fuzzy_subsequence(
    text: &str,
    orig: &str,
    pattern: &str,
) -> Option<(f32, Vec<(usize, usize)>)> {
    if pattern.is_empty() || pattern.len() > text.len() {
        return None;
    }
    // Hot path: ASCII names (the vast majority) operate purely on bytes. For ASCII, byte offsets
    // equal character indices, so no char vectors or per-start allocations are needed.
    if text.is_ascii() && orig.is_ascii() && pattern.is_ascii() {
        return fuzzy_subsequence_ascii(text, orig, pattern);
    }
    fuzzy_subsequence_unicode(text, orig, pattern)
}

fn fuzzy_subsequence_ascii(
    text: &str,
    orig: &str,
    pattern: &str,
) -> Option<(f32, Vec<(usize, usize)>)> {
    let t = text.as_bytes();
    let o = orig.as_bytes();
    let p = pattern.as_bytes();
    if p.len() > t.len() || p.len() > 64 {
        return None;
    }
    let n = p.len();
    let mut best: Option<(f32, [usize; 64])> = None;
    let mut start = 0usize;
    let mut tried = 0usize;

    while tried < 4 {
        // Find the next candidate for the first pattern byte.
        let Some(rel) = t[start..].iter().position(|&b| b == p[0]) else {
            break;
        };
        let s = start + rel;
        if t.len() - s < n {
            break;
        }
        let mut pos = [0usize; 64];
        pos[0] = s;
        let mut pi = 1usize;
        let mut scan = s + 1;
        while pi < n && scan < t.len() {
            if t[scan] == p[pi] {
                pos[pi] = scan;
                pi += 1;
            }
            scan += 1;
        }
        if pi < n {
            // Greedy failed from the earliest feasible start; no later start can succeed.
            break;
        }
        let mut consecutive = 0usize;
        let mut boundary_hits = 0usize;
        for k in 0..n {
            if k > 0 && pos[k] == pos[k - 1] + 1 {
                consecutive += 1;
            }
            if ascii_is_boundary(o, pos[k]) {
                boundary_hits += 1;
            }
        }
        let span = pos[n - 1] - pos[0] + 1;
        let gaps = span.saturating_sub(n) as f32;
        let raw = 300.0 + consecutive as f32 * 34.0 + boundary_hits as f32 * 24.0
            - gaps * 8.0
            - pos[0] as f32 * 2.0;
        let score = raw.clamp(140.0, 600.0);
        if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
            best = Some((score, pos));
        }
        tried += 1;
        start = s + 1;
    }

    best.map(|(score, pos)| {
        let mut out: Vec<(usize, usize)> = Vec::with_capacity(n);
        for &p in &pos[..n] {
            if let Some(last) = out.last_mut()
                && p == last.1
            {
                last.1 = p + 1;
                continue;
            }
            out.push((p, p + 1));
        }
        (score, out)
    })
}

#[inline]
fn ascii_is_boundary(o: &[u8], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let prev = o[i - 1];
    let cur = o[i];
    if !cur.is_ascii_alphanumeric() {
        return false;
    }
    if !prev.is_ascii_alphanumeric() {
        return true;
    }
    if prev.is_ascii_lowercase() && cur.is_ascii_uppercase() {
        return true;
    }
    if prev.is_ascii_digit() != cur.is_ascii_digit() {
        return true;
    }
    if prev.is_ascii_uppercase()
        && cur.is_ascii_uppercase()
        && o.get(i + 1).is_some_and(|c| c.is_ascii_lowercase())
    {
        return true;
    }
    false
}

fn fuzzy_subsequence_unicode(
    text: &str,
    orig: &str,
    pattern: &str,
) -> Option<(f32, Vec<(usize, usize)>)> {
    let tc: Vec<char> = pattern.chars().collect();
    if tc.is_empty() {
        return None;
    }
    let lc: Vec<char> = text.chars().collect();
    if tc.len() > lc.len() {
        return None;
    }
    let oc: Vec<char> = orig.chars().collect();
    let same_len = oc.len() == lc.len();

    let first = tc[0];
    let mut best: Option<(f32, Vec<usize>)> = None;
    let mut tried = 0usize;

    for start in 0..lc.len() {
        if lc[start] != first {
            continue;
        }
        if lc.len() - start < tc.len() {
            break;
        }
        let mut positions = Vec::with_capacity(tc.len());
        positions.push(start);
        let mut ti = 1usize;
        let mut pos = start + 1;
        while ti < tc.len() && pos < lc.len() {
            if lc[pos] == tc[ti] {
                positions.push(pos);
                ti += 1;
            }
            pos += 1;
        }
        if ti < tc.len() {
            break;
        }
        let mut consecutive = 0usize;
        let mut boundary_hits = 0usize;
        for (k, &p) in positions.iter().enumerate() {
            if k > 0 && p == positions[k - 1] + 1 {
                consecutive += 1;
            }
            let is_boundary = if same_len {
                crate::model::char_is_word_boundary(&oc, p)
            } else {
                p == 0 || !lc[p - 1].is_alphanumeric()
            };
            if is_boundary {
                boundary_hits += 1;
            }
        }
        let span = positions[positions.len() - 1] - positions[0] + 1;
        let gaps = span.saturating_sub(tc.len()) as f32;
        let raw = 300.0 + consecutive as f32 * 34.0 + boundary_hits as f32 * 24.0
            - gaps * 8.0
            - start as f32 * 2.0;
        let score = raw.clamp(140.0, 600.0);
        if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
            best = Some((score, positions));
        }
        tried += 1;
        if tried >= 8 {
            break;
        }
    }

    best.map(|(score, positions)| (score, merge_positions(&positions)))
}

fn merge_positions(positions: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &p in positions {
        if let Some(last) = out.last_mut() {
            if p == last.1 {
                last.1 = p + 1;
                continue;
            }
            if p < last.1 {
                continue;
            }
        }
        out.push((p, p + 1));
    }
    out
}

fn is_word_start(orig: &str, lower: &str, byte_pos: usize) -> bool {
    if byte_pos == 0 {
        return true;
    }
    let Some(prev_lower) = lower[..byte_pos].chars().next_back() else {
        return true;
    };
    if !prev_lower.is_alphanumeric() {
        return true;
    }
    // Camel-case boundary: rely on byte offsets matching (true for ASCII and most scripts).
    if let (Some(prev_orig), Some(cur_orig)) = (
        orig.get(..byte_pos).and_then(|s| s.chars().next_back()),
        orig.get(byte_pos..).and_then(|s| s.chars().next()),
    ) && prev_orig.is_lowercase()
        && cur_orig.is_uppercase()
    {
        return true;
    }
    false
}

fn merge_highlights(mut ranges: Vec<(usize, usize)>, char_count: usize) -> Vec<(usize, usize)> {
    ranges.retain(|(s, e)| s < e && *s < char_count);
    for r in &mut ranges {
        r.1 = r.1.min(char_count);
    }
    ranges.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (s, e) in ranges {
        if let Some(last) = out.last_mut()
            && s <= last.1
        {
            last.1 = last.1.max(e);
            continue;
        }
        out.push((s, e));
    }
    out
}

/// Glob-style matching with `*` (any sequence) and `?` (any single character).
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut mark = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = ti;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn literal_prefix(pattern: &str) -> &str {
    match pattern.find(['*', '?']) {
        Some(idx) => &pattern[..idx],
        None => pattern,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::query::parse_file_query;
    use std::path::Path;
    use std::sync::Arc;

    fn file(path: &str, size: u64) -> FileEntry {
        let kind = if path.ends_with(".app") {
            EntryKind::App
        } else {
            EntryKind::File
        };
        FileEntry::from_path(Path::new(path), kind, size, 0, 3).unwrap()
    }

    fn dir(path: &str) -> FileEntry {
        FileEntry::from_path(Path::new(path), EntryKind::Dir, 0, 0, 2).unwrap()
    }

    fn sample() -> Vec<FileEntry> {
        vec![
            file("/Users/me/Projects/ListaryMac/src/search.rs", 12_000),
            file("/Users/me/Projects/ListaryMac/README.md", 4_000),
            file("/Users/me/Documents/Annual Report 2025.pdf", 900_000),
            file("/Users/me/Documents/Invoice.pdf", 120_000),
            file("/Users/me/Downloads/Visual Note Demo.md", 2_000),
            file("/Users/me/Downloads/微信使用指南.docx", 30_000),
            file("/Users/me/Music/song.mp3", 5_000_000),
            dir("/Users/me/Projects"),
            dir("/Users/me/Documents/Taxes 2025"),
            file("/Applications/Safari.app/Contents/MacOS/Safari", 1),
        ]
        .into_iter()
        .chain(std::iter::once(
            FileEntry::from_parts(
                Arc::from("/Applications/Safari.app"),
                EntryKind::App,
                0,
                0,
                1,
            )
            .unwrap(),
        ))
        .collect()
    }

    fn run(query: &str, entries: &[FileEntry]) -> Vec<SearchHit> {
        let cfg = AppConfig::default();
        let fq = parse_file_query(query, &cfg, false);
        let usage = HashMap::new();
        let favs = HashSet::new();
        let ctx = SearchContext {
            usage: &usage,
            favorites: &favs,
            now: 1_700_000_000,
        };
        search_entries(entries, &fq, &ctx, 50)
    }

    fn names(hits: &[SearchHit]) -> Vec<String> {
        hits.iter().map(|h| h.entry.name().to_string()).collect()
    }

    #[test]
    fn exact_and_prefix_rank_first() {
        let entries = sample();
        let hits = run("invoice", &entries);
        assert_eq!(names(&hits)[0], "Invoice.pdf");
        let hits = run("annual", &entries);
        assert_eq!(names(&hits)[0], "Annual Report 2025.pdf");
        assert!(!hits[0].highlights.is_empty());
    }

    #[test]
    fn acronym_matching() {
        let entries = sample();
        let hits = run("vnd", &entries);
        assert_eq!(names(&hits)[0], "Visual Note Demo.md");
        let hits = run("ar25", &entries);
        assert_eq!(names(&hits)[0], "Annual Report 2025.pdf");
    }

    #[test]
    fn fuzzy_subsequence() {
        let entries = sample();
        let hits = run("serch", &entries);
        assert_eq!(names(&hits)[0], "search.rs");
        let hits = run("repot", &entries);
        assert_eq!(names(&hits)[0], "Annual Report 2025.pdf");
    }

    #[test]
    fn pinyin_matching() {
        let entries = sample();
        let hits = run("wx", &entries);
        assert_eq!(names(&hits)[0], "微信使用指南.docx");
        let hits = run("weixin", &entries);
        assert_eq!(names(&hits)[0], "微信使用指南.docx");
    }

    #[test]
    fn extension_and_filters() {
        let entries = sample();
        let hits = run("pdf", &entries);
        assert!(names(&hits).contains(&"Invoice.pdf".to_string()));
        let hits = run("doc: report", &entries);
        assert_eq!(names(&hits), vec!["Annual Report 2025.pdf"]);
        let hits = run("folder:", &entries);
        assert!(hits.iter().all(|h| h.entry.kind == EntryKind::Dir));
        assert!(!hits.is_empty());
        let hits = run("music", &entries);
        assert_eq!(names(&hits)[0], "song.mp3");
        let hits = run("music -song", &entries);
        assert!(names(&hits).is_empty());
        let hits = run("app:", &entries);
        assert_eq!(names(&hits), vec!["Safari.app"]);
    }

    #[test]
    fn wildcards_and_phrases() {
        assert!(wildcard_match("*.pdf", "annual report.pdf"));
        assert!(wildcard_match("a?n*", "annual"));
        assert!(!wildcard_match("*.pdf", "annual.docx"));
        let entries = sample();
        let hits = run("\"annual report\"", &entries);
        assert_eq!(names(&hits)[0], "Annual Report 2025.pdf");
        let hits = run("*.mp3", &entries);
        assert_eq!(names(&hits), vec!["song.mp3"]);
    }

    #[test]
    fn path_matching_and_scope() {
        let entries = sample();
        let hits = run("downloads", &entries);
        assert!(names(&hits).contains(&"Visual Note Demo.md".to_string()));
        let hits = run("projects/listary", &entries);
        assert_eq!(hits.len(), 2);

        let mut cfg = AppConfig::default();
        cfg.filters.push(crate::config::FilterConfig {
            enabled: true,
            keyword: "dl".into(),
            name_en: "Downloads".into(),
            name_zh: "下载".into(),
            target: crate::config::FilterTarget::Any,
            extensions: Vec::new(),
            scope: vec!["/Users/me/Downloads".into()],
            extra_query: String::new(),
        });
        let fq = parse_file_query("dl: note", &cfg, false);
        let usage = HashMap::new();
        let favs = HashSet::new();
        let ctx = SearchContext {
            usage: &usage,
            favorites: &favs,
            now: 0,
        };
        let hits = search_entries(&entries, &fq, &ctx, 50);
        assert_eq!(names(&hits), vec!["Visual Note Demo.md"]);
    }

    #[test]
    fn usage_and_favorites_boost_ranking() {
        let entries = vec![
            file("/a/report-draft.txt", 1),
            file("/a/report-final.txt", 1),
            file("/a/report-old.txt", 1),
        ];
        let mut usage = HashMap::new();
        usage.insert(
            "/a/report-old.txt".to_string(),
            UsageStat {
                count: 30,
                last_used: 1_700_000_000,
            },
        );
        let mut favs = HashSet::new();
        favs.insert("/a/report-final.txt".to_string());
        let cfg = AppConfig::default();
        let fq = parse_file_query("report", &cfg, false);
        let ctx = SearchContext {
            usage: &usage,
            favorites: &favs,
            now: 1_700_000_000,
        };
        let hits = search_entries(&entries, &fq, &ctx, 10);
        assert_eq!(names(&hits)[0], "report-final.txt");
        assert_eq!(names(&hits)[1], "report-old.txt");
    }

    #[test]
    fn empty_terms_with_filter_lists_recent_or_frequent_items() {
        let entries = sample();
        let cfg = AppConfig::default();
        let fq = parse_file_query("doc:", &cfg, false);
        let mut usage = HashMap::new();
        usage.insert(
            "/Users/me/Documents/Invoice.pdf".to_string(),
            UsageStat {
                count: 5,
                last_used: 1_000_000_000,
            },
        );
        let favs = HashSet::new();
        let ctx = SearchContext {
            usage: &usage,
            favorites: &favs,
            now: 1_600_000_000,
        };
        let hits = search_entries(&entries, &fq, &ctx, 10);
        assert_eq!(names(&hits)[0], "Invoice.pdf");
    }
}
