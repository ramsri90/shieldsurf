use crate::config::{BrowserConfig, FilterListConfig};
use crate::default_lists::BUNDLED_BASELINE_RULES;
use crate::ubo_resources::{builtin_ubo_resources, split_procedural_actions};
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct NetworkCheckOutcome {
    pub matched: bool,
    pub redirect: Option<String>,
    pub rewritten_url: Option<String>,
    pub filter: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CosmeticPayload {
    pub css: String,
    pub script: String,
}

pub struct ShieldEngine {
    pub engine: Engine,
    pub active_rules_count: usize,
}

impl ShieldEngine {
    pub fn load_or_build(config: &BrowserConfig) -> Self {
        let fingerprint = compute_config_fingerprint(config);
        let cache_path = BrowserConfig::engine_cache_path();
        let meta_path = BrowserConfig::data_dir().join("engine.meta");

        if let (Ok(saved_fp), Ok(bytes)) = (fs::read_to_string(&meta_path), fs::read(&cache_path)) {
            if saved_fp.trim() == fingerprint.to_string() {
                let mut engine = Engine::default();
                if engine.deserialize(&bytes).is_ok() {
                    engine.use_resources(builtin_ubo_resources());
                    let count = estimate_rule_count(config);
                    return Self {
                        engine,
                        active_rules_count: count,
                    };
                }
            }
        }

        let built = Self::build_fresh(config, fingerprint);
        let _ = fs::create_dir_all(BrowserConfig::data_dir());
        let serialized = built.engine.serialize();
        let _ = fs::write(&cache_path, serialized);
        let _ = fs::write(&meta_path, fingerprint.to_string());
        built
    }

    pub fn build_fresh(config: &BrowserConfig, fingerprint: u64) -> Self {
        let mut filter_set = FilterSet::new(false);
        let mut count = 0usize;

        filter_set.add_filter_list(BUNDLED_BASELINE_RULES.to_string(), ParseOptions::default());
        count += count_active_lines(BUNDLED_BASELINE_RULES);

        for list in &config.filter_lists {
            if !list.enabled {
                continue;
            }
            let list_file = list_file_path(&list.id);
            if let Ok(content) = fs::read_to_string(&list_file) {
                if !content.is_empty() {
                    count += count_active_lines(&content);
                    filter_set.add_filter_list(content, ParseOptions::default());
                }
            }
        }

        if !config.custom_rules.is_empty() {
            let joined = config.custom_rules.join("\n");
            count += count_active_lines(&joined);
            filter_set.add_filter_list(joined, ParseOptions::default());
        }

        let mut engine = Engine::new_with_filter_set(filter_set);
        engine.use_resources(builtin_ubo_resources());
        let _ = fingerprint;
        Self {
            engine,
            active_rules_count: count,
        }
    }

    pub fn check_network(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
        method: &str,
    ) -> NetworkCheckOutcome {
        let m = if method.trim().is_empty() {
            "get"
        } else {
            method
        };
        let Ok(req) = Request::new(url, source_url, request_type, m) else {
            return NetworkCheckOutcome {
                matched: false,
                redirect: None,
                rewritten_url: None,
                filter: None,
            };
        };

        let result = self.engine.check_network_request(&req);
        let matched = result.should_block();
        NetworkCheckOutcome {
            matched,
            redirect: result.redirect,
            rewritten_url: result.rewritten_url,
            filter: result.filter.map(|f| f.to_string()),
        }
    }

    pub fn cosmetic_for_url(&self, url: &str) -> CosmeticPayload {
        let resources = self.engine.url_cosmetic_resources(url);
        let mut css = String::new();
        if !resources.hide_selectors.is_empty() {
            let selectors: Vec<&str> = resources
                .hide_selectors
                .iter()
                .map(|s| s.as_str())
                .take(450)
                .collect();
            if !selectors.is_empty() {
                css.push_str(&selectors.join(", "));
                css.push_str(" { display: none !important; }\n");
            }
        }

        let (proc_css, proc_js) = split_procedural_actions(&resources.procedural_actions);
        css.push_str(&proc_css);

        let mut script = resources.injected_script;
        if !proc_js.is_empty() {
            if !script.is_empty() {
                script.push('\n');
            }
            script.push_str(&proc_js);
        }

        CosmeticPayload { css, script }
    }
}

pub fn list_file_path(id: &str) -> PathBuf {
    let safe_id: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    BrowserConfig::lists_dir().join(format!("{safe_id}.txt"))
}

pub fn count_active_lines(text: &str) -> usize {
    text.lines()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('!') && !t.starts_with('[')
        })
        .count()
}

fn estimate_rule_count(config: &BrowserConfig) -> usize {
    let mut count = count_active_lines(BUNDLED_BASELINE_RULES);
    for list in &config.filter_lists {
        if !list.enabled {
            continue;
        }
        let list_file = list_file_path(&list.id);
        if let Ok(content) = fs::read_to_string(&list_file) {
            if !content.is_empty() {
                count += count_active_lines(&content);
                continue;
            }
        }
        count += list.rule_count;
    }
    if !config.custom_rules.is_empty() {
        let joined = config.custom_rules.join("\n");
        count += count_active_lines(&joined);
    }
    count
}

pub fn compute_config_fingerprint(config: &BrowserConfig) -> u64 {
    compute_config_fingerprint_with_dir(config, &BrowserConfig::lists_dir())
}

fn compute_config_fingerprint_with_dir(config: &BrowserConfig, lists_dir: &std::path::Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    BUNDLED_BASELINE_RULES.hash(&mut hasher);
    config.custom_rules.hash(&mut hasher);
    for list in &config.filter_lists {
        list.id.hash(&mut hasher);
        list.enabled.hash(&mut hasher);
        list.last_updated.hash(&mut hasher);
        let safe_id: String = list
            .id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let p = lists_dir.join(format!("{safe_id}.txt"));
        if let Ok(bytes) = fs::read(&p) {
            bytes.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// Downloads a remote uBlock Origin / EasyList filter list using libsoup-3.0
/// (already linked by WebKitGTK) so no extra HTTP stack bloats memory.
#[cfg(unix)]
pub fn download_filter_list(list: &FilterListConfig) -> Result<usize, String> {
    use soup::prelude::*;

    let session = soup::Session::new();
    session.set_timeout(20);
    let msg = soup::Message::new("GET", &list.url)
        .map_err(|e| format!("Invalid URL {}: {e}", list.url))?;

    let bytes = session
        .send_and_read(&msg, gio::Cancellable::NONE)
        .map_err(|e| format!("Download failed for {}: {e}", list.name))?;

    let status = msg.status();
    if status != soup::Status::Ok {
        return Err(format!("HTTP {:?} downloading {}", status, list.name));
    }

    let text = std::str::from_utf8(bytes.as_ref())
        .map_err(|_| format!("Non-UTF8 filter list from {}", list.name))?;

    let count = count_active_lines(text);
    if count == 0 {
        return Err(format!("Empty filter list returned from {}", list.name));
    }

    fs::create_dir_all(BrowserConfig::lists_dir())
        .map_err(|e| format!("Cannot create lists dir: {e}"))?;
    fs::write(list_file_path(&list.id), text)
        .map_err(|e| format!("Cannot write list file: {e}"))?;

    Ok(count)
}

/// Downloads a remote uBlock Origin / EasyList filter list on Windows using `ureq`.
#[cfg(windows)]
pub fn download_filter_list(list: &FilterListConfig) -> Result<usize, String> {
    download_filter_list_into(list, &BrowserConfig::lists_dir())
}

#[cfg(windows)]
pub fn download_filter_list_into(
    list: &FilterListConfig,
    lists_dir: &std::path::Path,
) -> Result<usize, String> {
    use std::io::Read;

    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(20))
        .build();
    let resp = agent
        .get(&list.url)
        .call()
        .map_err(|e| format!("Download failed for {}: {e}", list.name))?;

    let status = resp.status();
    if status != 200 {
        return Err(format!("HTTP {status} downloading {}", list.name));
    }

    let mut text = String::new();
    resp.into_reader()
        .take(64 * 1024 * 1024)
        .read_to_string(&mut text)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidData {
                format!("Non-UTF8 filter list from {}", list.name)
            } else {
                format!("Download read failed for {}: {e}", list.name)
            }
        })?;

    let count = count_active_lines(&text);
    if count == 0 {
        return Err(format!("Empty filter list returned from {}", list.name));
    }

    let safe_id: String = list
        .id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    fs::create_dir_all(lists_dir).map_err(|e| format!("Cannot create lists dir: {e}"))?;
    fs::write(lists_dir.join(format!("{safe_id}.txt")), text)
        .map_err(|e| format!("Cannot write list file: {e}"))?;

    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ubo_redirect_and_ad_blocking() {
        let cfg = BrowserConfig::default();
        let shield = ShieldEngine::build_fresh(&cfg, 1);

        let ga = shield.check_network(
            "https://www.google-analytics.com/analytics.js",
            "https://example.com/",
            "script",
            "get",
        );
        assert!(ga.matched, "Expected Google Analytics to be blocked");
        assert!(
            ga.redirect
                .as_deref()
                .is_some_and(|r| r.starts_with("data:application/javascript")),
            "Expected uBO noopjs redirect for analytics.js, got {:?}",
            ga.redirect
        );

        let clean = shield.check_network(
            "https://example.com/assets/app.js",
            "https://example.com/",
            "script",
            "get",
        );
        assert!(!clean.matched, "Expected first-party app.js to be allowed");
    }

    #[test]
    fn test_cosmetic_and_procedural_hiding() {
        let mut cfg = BrowserConfig::default();
        cfg.custom_rules
            .push("example.com##div:has-text(Sponsored)".to_string());
        cfg.custom_rules
            .push("example.com##body:style(overflow: auto !important)".to_string());
        let shield = ShieldEngine::build_fresh(&cfg, 1);
        let cosmetic = shield.cosmetic_for_url("https://example.com/");
        assert!(cosmetic.css.contains(".adsbygoogle"));
        assert!(cosmetic.css.contains("overflow: auto !important"));
        assert!(cosmetic.script.contains("has-text"));
    }

    #[test]
    fn test_fingerprint_hashes_file_contents_not_length() {
        let dir = std::env::temp_dir().join(format!("shieldsurf_fp_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let mut cfg = BrowserConfig::default();
        for l in &mut cfg.filter_lists {
            l.enabled = false;
        }
        if let Some(first) = cfg.filter_lists.first_mut() {
            first.enabled = true;
            let p = dir.join(format!("{}.txt", first.id));
            fs::write(&p, "||ads-aaaa.com^\n").unwrap();
            let fp1 = compute_config_fingerprint_with_dir(&cfg, &dir);
            // Same byte length, different content!
            fs::write(&p, "||ads-bbbb.com^\n").unwrap();
            let fp2 = compute_config_fingerprint_with_dir(&cfg, &dir);
            assert_ne!(fp1, fp2, "fingerprint must change when list file content changes even at identical length");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_estimate_rule_count_matches_build_fresh_for_custom_rules() {
        let mut cfg = BrowserConfig::default();
        for l in &mut cfg.filter_lists {
            l.enabled = false;
        }
        cfg.custom_rules = vec![
            "! comment".to_string(),
            "".to_string(),
            "||tracker.example^".to_string(),
            "example.com##.ad".to_string(),
        ];
        let built = ShieldEngine::build_fresh(&cfg, 1);
        assert_eq!(estimate_rule_count(&cfg), built.active_rules_count);
    }

    #[cfg(windows)]
    #[test]
    fn test_failed_list_download_preserves_old_cache() {
        let dir = std::env::temp_dir().join(format!("shieldsurf_dl_keep_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let cached_path = dir.join("test_list.txt");
        let old_rules = "||cached-old-ad.example^\n";
        fs::write(&cached_path, old_rules).unwrap();

        let list = FilterListConfig {
            id: "test_list".to_string(),
            name: "Test List".to_string(),
            url: "http://127.0.0.1:1/unreachable.txt".to_string(),
            enabled: true,
            rule_count: 1,
            last_updated: None,
        };
        let res = download_filter_list_into(&list, &dir);
        assert!(res.is_err());
        assert_eq!(fs::read_to_string(&cached_path).unwrap(), old_rules);
        let _ = fs::remove_dir_all(&dir);
    }
}
