use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

/// Personal search engine choice for normal and private tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SearchEngine {
    #[default]
    BraveSearch,
    DuckDuckGo,
    #[serde(other)]
    LegacyRedirectToBrave,
}

impl SearchEngine {
    pub fn label(self) -> &'static str {
        match self {
            SearchEngine::BraveSearch | SearchEngine::LegacyRedirectToBrave => "Brave Search",
            SearchEngine::DuckDuckGo => "DuckDuckGo",
        }
    }

    /// Form action URL for the New Tab search box.
    pub fn search_action_url(self) -> &'static str {
        match self {
            SearchEngine::BraveSearch | SearchEngine::LegacyRedirectToBrave => {
                "https://search.brave.com/search"
            }
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/",
        }
    }

    pub fn search_url(self, query: &str) -> String {
        let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        match self {
            SearchEngine::DuckDuckGo => format!("https://duckduckgo.com/?q={encoded}"),
            SearchEngine::BraveSearch | SearchEngine::LegacyRedirectToBrave => {
                format!("https://search.brave.com/search?q={encoded}")
            }
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "brave" => Some(SearchEngine::BraveSearch),
            "duckduckgo" => Some(SearchEngine::DuckDuckGo),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "duckduckgo",
            SearchEngine::BraveSearch | SearchEngine::LegacyRedirectToBrave => "brave",
        }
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
    /// Search engine used for normal tabs (omnibox + New Tab search box).
    pub search_engine: SearchEngine,
    /// Search engine used for private tabs (omnibox + New Tab search box).
    pub private_search_engine: SearchEngine,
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
            private_search_engine: SearchEngine::BraveSearch,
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
    #[cfg(unix)]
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

    #[cfg(windows)]
    pub fn data_dir() -> PathBuf {
        if let Ok(override_dir) = std::env::var("SHIELDSURF_DATA_DIR") {
            let trimmed = override_dir.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.is_empty() {
                return PathBuf::from(local).join("shieldsurf");
            }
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

    fn normalize_loaded(mut cfg: Self) -> Self {
        if cfg.search_engine == SearchEngine::LegacyRedirectToBrave {
            cfg.search_engine = SearchEngine::BraveSearch;
        }
        if cfg.private_search_engine == SearchEngine::LegacyRedirectToBrave {
            cfg.private_search_engine = SearchEngine::BraveSearch;
        }
        // uBlock Origin lists are no longer shipped: drop them from older configs
        cfg.filter_lists.retain(|l| !l.id.starts_with("ublock_"));
        // Ensure any newly added default lists are present
        for def in crate::default_lists::default_filter_lists() {
            if !cfg.filter_lists.iter().any(|l| l.id == def.id) {
                cfg.filter_lists.push(def);
            }
        }
        cfg
    }

    fn from_json_str(raw: &str) -> Result<Self, serde_json::Error> {
        let cfg = serde_json::from_str::<Self>(raw)?;
        Ok(Self::normalize_loaded(cfg))
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(cfg) = Self::from_json_str(&raw) {
                return cfg;
            }
        }
        #[cfg(windows)]
        if !path.exists() {
            let legacy_path = PathBuf::from("config.json");
            if let Ok(raw) = fs::read_to_string(&legacy_path) {
                if let Ok(cfg) = Self::from_json_str(&raw) {
                    let _ = cfg.save();
                    return cfg;
                }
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

    pub fn search_engine_for(&self, is_private: bool) -> SearchEngine {
        if is_private {
            self.private_search_engine
        } else {
            self.search_engine
        }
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

#[cfg(test)]
mod tests {
    #[test]
    fn old_ublock_lists_are_dropped_on_load() {
        let mut old = super::BrowserConfig::default();
        let mut list = old.filter_lists[0].clone();
        list.id = "ublock_filters".to_string();
        old.filter_lists.push(list);
        let raw = serde_json::to_string(&old).unwrap();
        let cfg = super::BrowserConfig::from_json_str(&raw).unwrap();
        assert!(cfg.filter_lists.iter().all(|l| !l.id.starts_with("ublock_")));
        assert!(cfg.filter_lists.iter().any(|l| l.id == "easylist"));
    }

    use super::*;

    #[test]
    fn test_search_engine_urls() {
        assert_eq!(
            SearchEngine::BraveSearch.search_url("rust browser adblock"),
            "https://search.brave.com/search?q=rust+browser+adblock"
        );
        assert_eq!(
            SearchEngine::DuckDuckGo.search_url("rust browser adblock"),
            "https://duckduckgo.com/?q=rust+browser+adblock"
        );
        assert_eq!(
            SearchEngine::BraveSearch.search_action_url(),
            "https://search.brave.com/search"
        );
        assert_eq!(
            SearchEngine::DuckDuckGo.search_action_url(),
            "https://duckduckgo.com/"
        );
    }

    #[test]
    fn test_private_search_engine_config() {
        let mut cfg = BrowserConfig::default();
        assert_eq!(cfg.search_engine_for(false), SearchEngine::BraveSearch);
        assert_eq!(cfg.search_engine_for(true), SearchEngine::BraveSearch);
        cfg.private_search_engine = SearchEngine::DuckDuckGo;
        assert_eq!(cfg.search_engine_for(false), SearchEngine::BraveSearch);
        assert_eq!(cfg.search_engine_for(true), SearchEngine::DuckDuckGo);
        assert_eq!(
            SearchEngine::from_id("duckduckgo"),
            Some(SearchEngine::DuckDuckGo)
        );
        assert_eq!(SearchEngine::DuckDuckGo.id(), "duckduckgo");
    }

    #[test]
    fn test_legacy_and_unknown_search_engine_variants() {
        let json = r#"{
            "search_engine": "LegacyRedirectToBrave",
            "private_search_engine": "SomeRemovedEngine"
        }"#;
        let cfg = BrowserConfig::from_json_str(json).expect("legacy config should parse");
        assert_eq!(cfg.search_engine, SearchEngine::BraveSearch);
        assert_eq!(cfg.private_search_engine, SearchEngine::BraveSearch);
    }

    #[test]
    fn test_missing_private_search_engine_defaults_to_brave() {
        let json = r#"{
            "search_engine": "DuckDuckGo"
        }"#;
        let cfg = BrowserConfig::from_json_str(json).expect("config without private engine should parse");
        assert_eq!(cfg.search_engine, SearchEngine::DuckDuckGo);
        assert_eq!(cfg.private_search_engine, SearchEngine::BraveSearch);
    }

    #[test]
    fn test_save_load_round_trip_search_engines() {
        let temp_dir = std::env::temp_dir().join(format!(
            "shieldsurf_config_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&temp_dir).unwrap();
        let cfg_path = temp_dir.join("config.json");

        let mut cfg = BrowserConfig::default();
        cfg.search_engine = SearchEngine::BraveSearch;
        cfg.private_search_engine = SearchEngine::DuckDuckGo;

        let json = serde_json::to_string_pretty(&cfg).unwrap();
        fs::write(&cfg_path, json).unwrap();

        let loaded_raw = fs::read_to_string(&cfg_path).unwrap();
        let loaded = BrowserConfig::from_json_str(&loaded_raw).unwrap();
        assert_eq!(loaded.search_engine_for(false), SearchEngine::BraveSearch);
        assert_eq!(loaded.search_engine_for(true), SearchEngine::DuckDuckGo);

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
