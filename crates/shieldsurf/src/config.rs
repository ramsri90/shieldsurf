use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

/// Pure Brave Search backend (invisible to user UI, zero search-engine clutter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SearchEngine {
    #[default]
    BraveSearch,
    #[serde(other)]
    LegacyRedirectToBrave,
}

impl SearchEngine {
    pub fn search_url(self, query: &str) -> String {
        let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        format!("https://search.brave.com/search?q={encoded}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterListConfig {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub rule_count: usize,
    pub last_updated: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub title: String,
    pub url: String,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserConfig {
    pub homepage: String,
    pub search_engine: SearchEngine,
    pub shields_global_enabled: bool,
    pub cosmetic_filtering_enabled: bool,
    pub block_third_party_scripts: bool,
    pub block_remote_fonts: bool,
    pub strip_tracking_params: bool,
    pub upgrade_https: bool,
    pub block_third_party_cookies: bool,
    pub send_gpc_dnt: bool,
    pub low_memory_mode: bool,
    pub auto_sleep_seconds: u64,
    pub memory_limit_mb: u32,
    pub disabled_shields_hosts: HashSet<String>,
    pub custom_rules: Vec<String>,
    pub filter_lists: Vec<FilterListConfig>,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            homepage: "shield://home".to_string(),
            search_engine: SearchEngine::BraveSearch,
            shields_global_enabled: true,
            cosmetic_filtering_enabled: true,
            block_third_party_scripts: false,
            block_remote_fonts: false,
            strip_tracking_params: true,
            upgrade_https: false,
            block_third_party_cookies: false,
            send_gpc_dnt: true,
            low_memory_mode: true,
            auto_sleep_seconds: 300,
            memory_limit_mb: 1024,
            disabled_shields_hosts: HashSet::new(),
            custom_rules: Vec::new(),
            filter_lists: crate::default_lists::default_filter_lists(),
            bookmarks: vec![
                Bookmark {
                    title: "Wikipedia".to_string(),
                    url: "https://en.wikipedia.org".to_string(),
                },
                Bookmark {
                    title: "GitHub".to_string(),
                    url: "https://github.com".to_string(),
                },
                Bookmark {
                    title: "Rust Lang".to_string(),
                    url: "https://www.rust-lang.org".to_string(),
                },
            ],
            history: Vec::new(),
        }
    }
}

impl BrowserConfig {
    pub fn data_dir() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("shieldsurf");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local/share/shieldsurf");
        }
        PathBuf::from(".shieldsurf")
    }

    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.json")
    }

    pub fn lists_dir() -> PathBuf {
        Self::data_dir().join("lists")
    }

    pub fn engine_cache_path() -> PathBuf {
        Self::data_dir().join("engine.dat")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&raw) {
                cfg.search_engine = SearchEngine::BraveSearch;
                // Ensure any newly added default uBO lists are present
                for def in crate::default_lists::default_filter_lists() {
                    if !cfg.filter_lists.iter().any(|l| l.id == def.id) {
                        cfg.filter_lists.push(def);
                    }
                }
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = Self::data_dir();
        fs::create_dir_all(&dir)?;
        let json = serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string());
        fs::write(Self::config_path(), json)
    }

    pub fn is_shields_enabled_for(&self, host: Option<&str>) -> bool {
        if !self.shields_global_enabled {
            return false;
        }
        match host {
            Some(h) if !h.is_empty() => !self.disabled_shields_hosts.contains(&h.to_ascii_lowercase()),
            _ => true,
        }
    }

    pub fn record_history(&mut self, title: &str, url: &str) {
        if url.starts_with("shield://")
            || url.starts_with("about:")
            || url.starts_with("data:")
            || url.is_empty()
        {
            return;
        }
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Some(last) = self.history.first_mut() {
            if last.url == url {
                if !title.is_empty() {
                    last.title = title.to_string();
                }
                last.timestamp = ts;
                return;
            }
        }
        self.history.insert(
            0,
            HistoryEntry {
                title: if title.is_empty() {
                    url.to_string()
                } else {
                    title.to_string()
                },
                url: url.to_string(),
                timestamp: ts,
            },
        );
        self.history.truncate(400);
    }
}
