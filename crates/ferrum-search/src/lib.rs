use ferrum_core::FileEntry;
use ferrum_vfs_local::LocalVfs;
use ignore::WalkBuilder;
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use std::path::PathBuf;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Filter result referencing an index in the source entry list plus its fuzzy score.
#[derive(Debug, Clone)]
pub struct FilterMatch {
    pub index: usize,
    pub score: u32,
}

/// Instant in-memory fuzzy filter backed by `nucleo-matcher`.
pub struct LiveFilter {
    matcher: Matcher,
}

impl Default for LiveFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveFilter {
    pub fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
        }
    }

    /// Filter `entries` by fuzzy query, returning matching indices sorted by relevance score.
    pub fn filter(&mut self, entries: &[FileEntry], query: &str) -> Vec<FilterMatch> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return (0..entries.len())
                .map(|index| FilterMatch { index, score: 0 })
                .collect();
        }

        let pattern = Pattern::new(
            trimmed,
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );

        let mut buf = Vec::new();
        let mut matches = Vec::new();

        for (index, entry) in entries.iter().enumerate() {
            buf.clear();
            let haystack = Utf32Str::new(&entry.name, &mut buf);
            if let Some(score) = pattern.score(haystack, &mut self.matcher) {
                matches.push(FilterMatch { index, score });
            }
        }

        matches.sort_unstable_by(|a, b| b.score.cmp(&a.score).then_with(|| a.index.cmp(&b.index)));
        matches
    }

    /// Fuzzy-match arbitrary text items (used for Command Palette `Ctrl+K`).
    pub fn match_strings(&mut self, items: &[&str], query: &str) -> Vec<FilterMatch> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return (0..items.len())
                .map(|index| FilterMatch { index, score: 0 })
                .collect();
        }
        let pattern = Pattern::new(
            trimmed,
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );
        let mut buf = Vec::new();
        let mut matches = Vec::new();
        for (index, item) in items.iter().enumerate() {
            buf.clear();
            let haystack = Utf32Str::new(item, &mut buf);
            if let Some(score) = pattern.score(haystack, &mut self.matcher) {
                matches.push(FilterMatch { index, score });
            }
        }
        matches.sort_unstable_by(|a, b| b.score.cmp(&a.score).then_with(|| a.index.cmp(&b.index)));
        matches
    }
}

/// Parameters for a background parallel recursive search.
#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub root: PathBuf,
    pub pattern: String,
    pub include_hidden: bool,
    pub respect_gitignore: bool,
    pub extension_filter: Option<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub max_results: usize,
}

impl SearchQuery {
    pub fn new(root: PathBuf, pattern: impl Into<String>) -> Self {
        Self {
            root,
            pattern: pattern.into(),
            include_hidden: false,
            respect_gitignore: false,
            extension_filter: None,
            min_size: None,
            max_size: None,
            max_results: 2000,
        }
    }
}

/// A single streaming search result.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub entry: FileEntry,
    pub relative_path: String,
    pub score: u32,
}

/// Parallel cancellable recursive file searcher using `ignore::WalkBuilder` + `nucleo-matcher`.
pub fn spawn_recursive_search(
    query: SearchQuery,
    cancel: CancellationToken,
) -> mpsc::Receiver<SearchHit> {
    let (tx, rx) = mpsc::channel::<SearchHit>(256);

    tokio::task::spawn_blocking(move || {
        let mut builder = WalkBuilder::new(&query.root);
        builder
            .hidden(!query.include_hidden)
            .git_ignore(query.respect_gitignore)
            .git_global(query.respect_gitignore)
            .git_exclude(query.respect_gitignore)
            .follow_links(false);

        let pat = Pattern::new(
            query.pattern.trim(),
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );
        let ext_filter = query
            .extension_filter
            .as_deref()
            .map(|e| e.trim_start_matches('.').to_ascii_lowercase());

        let pattern_empty = query.pattern.trim().is_empty();
        let count = std::sync::atomic::AtomicUsize::new(0);
        let root_clone = query.root.clone();

        builder.build_parallel().run(|| {
            let tx = tx.clone();
            let cancel = cancel.clone();
            let pat = pat.clone();
            let ext_filter = ext_filter.clone();
            let root = root_clone.clone();
            let min_size = query.min_size;
            let max_size = query.max_size;
            let max_results = query.max_results;
            let count = &count;
            let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
            let mut buf = Vec::new();

            Box::new(move |res| {
                if cancel.is_cancelled()
                    || count.load(std::sync::atomic::Ordering::Relaxed) >= max_results
                {
                    return ignore::WalkState::Quit;
                }

                let Ok(dent) = res else {
                    return ignore::WalkState::Continue;
                };
                if dent.depth() == 0 {
                    return ignore::WalkState::Continue;
                }
                let path = dent.path();

                if let Some(ref ext) = ext_filter {
                    let matches_ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case(ext));
                    if !matches_ext {
                        return ignore::WalkState::Continue;
                    }
                }

                let rel = path
                    .strip_prefix(&root)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .to_string();

                let score = if pattern_empty {
                    1
                } else {
                    buf.clear();
                    let hay = Utf32Str::new(&rel, &mut buf);
                    match pat.score(hay, &mut matcher) {
                        Some(s) => s,
                        None => return ignore::WalkState::Continue,
                    }
                };

                let Ok(entry) = LocalVfs::entry_from_path_sync(path) else {
                    return ignore::WalkState::Continue;
                };

                if let Some(min) = min_size
                    && entry.size < min
                {
                    return ignore::WalkState::Continue;
                }
                if let Some(max) = max_size
                    && entry.size > max
                {
                    return ignore::WalkState::Continue;
                }

                let prev = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if prev >= max_results {
                    return ignore::WalkState::Quit;
                }

                if tx
                    .blocking_send(SearchHit {
                        entry,
                        relative_path: rel,
                        score,
                    })
                    .is_err()
                {
                    return ignore::WalkState::Quit;
                }

                ignore::WalkState::Continue
            })
        });
    });

    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn recursive_search_finds_nested_files() {
        let dir = tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("alpha/beta")).unwrap();
        std::fs::write(dir.path().join("alpha/beta/report_2026.md"), "hi").unwrap();
        std::fs::write(dir.path().join("other.txt"), "bye").unwrap();

        let query = SearchQuery::new(dir.path().to_path_buf(), "rep2026");
        let mut rx = spawn_recursive_search(query, CancellationToken::new());
        let mut hits = Vec::new();
        while let Some(h) = rx.recv().await {
            hits.push(h);
        }
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry.name, "report_2026.md");
    }

    #[test]
    fn live_filter_ranks_fuzzy_matches() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        std::fs::write(dir.path().join("README.md"), "").unwrap();
        let entries = vec![
            LocalVfs::entry_from_path_sync(&dir.path().join("Cargo.toml")).unwrap(),
            LocalVfs::entry_from_path_sync(&dir.path().join("README.md")).unwrap(),
        ];
        let mut filter = LiveFilter::new();
        let res = filter.filter(&entries, "crg");
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].index, 0);
    }
}
