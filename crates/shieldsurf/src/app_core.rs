use crate::adblock_engine::ShieldEngine;
use crate::ipc::SharedShieldState;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Pure-Rust tab metadata shared across platform UI backends.
#[derive(Debug, Clone)]
pub struct TabMeta {
    pub id: u64,
    pub page_id: u64,
    pub title: String,
    pub url: String,
    pub is_loading: bool,
    pub is_private: bool,
    pub is_sleeping: bool,
    pub progress: f64,
    pub last_active: Instant,
    pub history_stack: Vec<String>,
    pub history_index: usize,
    /// Per-tab zoom factor (1.0 = 100%). Windows-only UI reads/apply it.
    pub zoom_factor: f64,
}

impl TabMeta {
    pub fn new(id: u64, page_id: u64, url: &str, is_private: bool) -> Self {
        let title = if url == "shield://home" {
            if is_private {
                "Private Tab".to_string()
            } else {
                "New Tab".to_string()
            }
        } else {
            url.to_string()
        };
        Self {
            id,
            page_id,
            title,
            url: url.to_string(),
            is_loading: false,
            is_private,
            is_sleeping: false,
            progress: 0.0,
            last_active: Instant::now(),
            history_stack: vec![url.to_string()],
            history_index: 0,
            zoom_factor: 1.0,
        }
    }

    pub fn record_navigation(&mut self, url: &str) {
        if self.history_stack.get(self.history_index).map(String::as_str) == Some(url) {
            return;
        }
        if self.history_index + 1 < self.history_stack.len() {
            self.history_stack.truncate(self.history_index + 1);
        }
        self.history_stack.push(url.to_string());
        self.history_index = self.history_stack.len().saturating_sub(1);
        self.url = url.to_string();
    }

    pub fn can_go_back(&self) -> bool {
        self.history_index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_index + 1 < self.history_stack.len()
    }
}

/// Cycles tab index forward (`Ctrl+Tab`) or backward (`Ctrl+Shift+Tab`), wrapping at both ends.
pub fn cycle_tab_index(current: usize, len: usize, forward: bool) -> usize {
    if len <= 1 {
        return 0;
    }
    let cur = current % len;
    if forward {
        (cur + 1) % len
    } else if cur == 0 {
        len - 1
    } else {
        cur - 1
    }
}

/// Returns IDs of inactive tabs eligible for auto-sleep.
/// Skips the active tab, already sleeping tabs, and internal `shield://` pages.
pub fn pick_tabs_to_auto_sleep(
    tabs: &[TabMeta],
    active_id: Option<u64>,
    auto_sleep_seconds: u64,
    now: Instant,
) -> Vec<u64> {
    if auto_sleep_seconds == 0 {
        return Vec::new();
    }
    tabs.iter()
        .filter(|t| Some(t.id) != active_id)
        .filter(|t| !t.is_sleeping && !t.url.starts_with("shield://"))
        .filter(|t| now.duration_since(t.last_active).as_secs() >= auto_sleep_seconds)
        .map(|t| t.id)
        .collect()
}

/// Rebuilds the shared adblock engine from current config, clears the cosmetic cache,
/// and persists `engine.dat` + `engine.meta` to disk.
pub fn rebuild_and_persist_engine(state: &mut SharedShieldState) -> usize {
    let fingerprint = crate::adblock_engine::compute_config_fingerprint(&state.config);
    let built = ShieldEngine::build_fresh(&state.config, fingerprint);
    let count = built.active_rules_count;
    let _ = std::fs::create_dir_all(crate::config::BrowserConfig::data_dir());
    let serialized = built.engine.serialize();
    let _ = std::fs::write(crate::config::BrowserConfig::engine_cache_path(), serialized);
    let _ = std::fs::write(
        crate::config::BrowserConfig::data_dir().join("engine.meta"),
        fingerprint.to_string(),
    );
    state.set_engine(built);
    count
}

/// Returns a safe, non-colliding destination path inside `dir` for a downloaded file.
pub fn sanitize_download_path(dir: &Path, suggested: &str) -> PathBuf {
    let raw_name = Path::new(suggested)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download");
    let cleaned: String = raw_name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    let file_name = if trimmed.is_empty() {
        "download"
    } else {
        trimmed
    };

    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }

    let p = Path::new(file_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("download");
    let ext = p.extension().and_then(|e| e.to_str());
    for i in 1..10_000 {
        let next_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({i}).{e}"),
            _ => format!("{stem} ({i})"),
        };
        let next = dir.join(next_name);
        if !next.exists() {
            return next;
        }
    }
    dir.join(file_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_cycle_tab_index_wraps_both_ends() {
        assert_eq!(cycle_tab_index(0, 0, true), 0);
        assert_eq!(cycle_tab_index(0, 1, true), 0);
        assert_eq!(cycle_tab_index(0, 1, false), 0);

        assert_eq!(cycle_tab_index(0, 3, true), 1);
        assert_eq!(cycle_tab_index(1, 3, true), 2);
        assert_eq!(cycle_tab_index(2, 3, true), 0);

        assert_eq!(cycle_tab_index(2, 3, false), 1);
        assert_eq!(cycle_tab_index(1, 3, false), 0);
        assert_eq!(cycle_tab_index(0, 3, false), 2);
    }

    #[test]
    fn test_pick_tabs_to_auto_sleep() {
        let now = Instant::now();
        let old = now - Duration::from_secs(400);
        let tabs = vec![
            TabMeta {
                last_active: old,
                ..TabMeta::new(1, 1, "https://example.com", false)
            },
            TabMeta {
                last_active: old,
                ..TabMeta::new(2, 2, "https://rust-lang.org", true)
            },
            TabMeta {
                last_active: old,
                ..TabMeta::new(3, 3, "shield://home", false)
            },
            TabMeta {
                last_active: now,
                ..TabMeta::new(4, 4, "https://github.com", false)
            },
        ];
        assert_eq!(pick_tabs_to_auto_sleep(&tabs, Some(1), 300, now), vec![2]);
        assert!(pick_tabs_to_auto_sleep(&tabs, Some(1), 0, now).is_empty());
    }

    #[test]
    fn test_sanitize_download_path_prevents_traversal() {
        let base = Path::new("downloads_test_nonexistent");
        let p = sanitize_download_path(base, "../../evil:file*.exe");
        assert_eq!(p.parent(), Some(base));
        assert_eq!(p.file_name().and_then(|s| s.to_str()), Some("evil_file_.exe"));
    }
}
