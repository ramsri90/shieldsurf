use crate::adblock_engine::{CosmeticPayload, ShieldEngine};
use crate::config::BrowserConfig;
use crate::privacy::{extract_host, maybe_upgrade_https, strip_tracking_params};
use std::collections::{HashMap, VecDeque};
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(unix)]
use std::thread;

/// Platform-independent result of evaluating a network request against the shared engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestDecision {
    Allow { send_gpc_dnt: bool },
    Block,
    Redirect { url: String, send_gpc_dnt: bool },
}

impl RequestDecision {
    pub fn to_wire_line(&self) -> String {
        match self {
            RequestDecision::Allow { send_gpc_dnt: true } => "A1\n".to_string(),
            RequestDecision::Allow { send_gpc_dnt: false } => "A\n".to_string(),
            RequestDecision::Block => "B\n".to_string(),
            RequestDecision::Redirect {
                url,
                send_gpc_dnt: true,
            } => format!("R\t{url}\n"),
            RequestDecision::Redirect {
                url,
                send_gpc_dnt: false,
            } => format!("R0\t{url}\n"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BlockedItem {
    pub url: String,
    pub resource_type: String,
    pub filter: String,
}

#[derive(Debug, Default, Clone)]
pub struct PageStats {
    pub blocked_count: u64,
    pub recent_blocked: VecDeque<BlockedItem>,
}

#[derive(Debug, Default)]
pub struct PageTelemetry {
    pub page_stats: HashMap<u64, PageStats>,
    pub page_hosts: HashMap<u64, String>,
}

pub struct SharedShieldState {
    pub config: BrowserConfig,
    pub engine: ShieldEngine,
    pub telemetry: Mutex<PageTelemetry>,
    pub cosmetic_cache: Mutex<HashMap<String, CosmeticPayload>>,
    pub total_blocked: Arc<AtomicU64>,
}

impl SharedShieldState {
    pub fn new(config: BrowserConfig, engine: ShieldEngine) -> Self {
        Self {
            config,
            engine,
            telemetry: Mutex::new(PageTelemetry::default()),
            cosmetic_cache: Mutex::new(HashMap::new()),
            total_blocked: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn set_engine(&mut self, engine: ShieldEngine) {
        self.engine = engine;
        if let Ok(mut cache) = self.cosmetic_cache.lock() {
            cache.clear();
        }
    }

    pub fn cosmetic_for_url_cached(&self, url: &str) -> CosmeticPayload {
        let key = extract_host(url)
            .filter(|_| !url.contains("youtube.com"))
            .unwrap_or_else(|| url.to_string());
        if let Ok(cache) = self.cosmetic_cache.lock() {
            if let Some(hit) = cache.get(&key) {
                return hit.clone();
            }
        }
        let payload = self.engine.cosmetic_for_url(url);
        if let Ok(mut cache) = self.cosmetic_cache.lock() {
            if cache.len() >= 96 {
                cache.clear();
            }
            cache.insert(key, payload.clone());
        }
        payload
    }

    pub fn set_page_url(&self, page_id: u64, url: &str) {
        if let Some(host) = extract_host(url) {
            if let Ok(mut t) = self.telemetry.lock() {
                t.page_hosts.insert(page_id, host);
            }
        }
    }

    pub fn page_host(&self, page_id: u64) -> Option<String> {
        self.telemetry
            .lock()
            .ok()
            .and_then(|t| t.page_hosts.get(&page_id).cloned())
    }

    pub fn reset_page_stats(&self, page_id: u64) {
        if let Ok(mut t) = self.telemetry.lock() {
            t.page_stats.remove(&page_id);
        }
    }

    pub fn blocked_for_page(&self, page_id: u64) -> PageStats {
        self.telemetry
            .lock()
            .ok()
            .and_then(|t| t.page_stats.get(&page_id).cloned())
            .unwrap_or_default()
    }

    pub fn blocked_count_for_page(&self, page_id: u64) -> u64 {
        self.telemetry
            .lock()
            .ok()
            .and_then(|t| t.page_stats.get(&page_id).map(|s| s.blocked_count))
            .unwrap_or(0)
    }

    pub fn record_blocked(&self, page_id: u64, url: &str, res_type: &str, filter: Option<String>) {
        if std::env::var_os("SHIELDSURF_DEBUG_BLOCK").is_some() {
            eprintln!("BLOCKED [page={page_id} {res_type}] {url} ({})", filter.as_deref().unwrap_or("rule"));
        }
        self.total_blocked.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut t) = self.telemetry.lock() {
            let entry = t.page_stats.entry(page_id).or_default();
            entry.blocked_count += 1;
            if entry.recent_blocked.len() >= 40 {
                entry.recent_blocked.pop_back();
            }
            entry.recent_blocked.push_front(BlockedItem {
                url: url.to_string(),
                resource_type: res_type.to_string(),
                filter: filter.unwrap_or_else(|| "Matched uBO filter rule".to_string()),
            });
        }
    }
}

#[cfg(unix)]
pub fn default_socket_path() -> PathBuf {
    let base = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(base).join(format!("shieldsurf-{}.sock", std::process::id()))
}

#[cfg(unix)]
pub fn start_ipc_server(
    socket_path: PathBuf,
    state: Arc<RwLock<SharedShieldState>>,
) -> std::io::Result<()> {
    let _ = std::fs::remove_file(&socket_path);
    let listener = UnixListener::bind(&socket_path)?;

    thread::Builder::new()
        .name("shield-ipc-accept".to_string())
        .spawn(move || {
            for stream_res in listener.incoming() {
                if let Ok(stream) = stream_res {
                    let st = Arc::clone(&state);
                    let _ = thread::Builder::new()
                        .name("shield-ipc-worker".to_string())
                        .spawn(move || handle_client(stream, st));
                }
            }
        })?;

    Ok(())
}

#[cfg(unix)]
fn handle_client(stream: UnixStream, state: Arc<RwLock<SharedShieldState>>) {
    let Ok(writer_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut writer = writer_stream;
    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let response = process_request_line(line.trim_end_matches(['\r', '\n']), &state);
                if writer.write_all(response.as_bytes()).is_err() {
                    break;
                }
            }
        }
    }
}

fn registrable_domain(host: &str) -> String {
    let lower = host.trim().to_ascii_lowercase();
    if let Some(dom) = psl::domain(lower.as_bytes()) {
        if let Ok(s) = std::str::from_utf8(dom.as_bytes()) {
            return s.to_string();
        }
    }
    lower
}

pub fn is_third_party_host(req_url: &str, page_host: Option<&str>) -> bool {
    let Some(ph) = page_host else {
        return false;
    };
    let Some(rh) = extract_host(req_url) else {
        return false;
    };
    registrable_domain(&rh) != registrable_domain(ph)
}

pub fn evaluate_request(
    state: &Arc<RwLock<SharedShieldState>>,
    page_id: u64,
    res_type: &str,
    source_uri: &str,
    request_uri: &str,
) -> RequestDecision {
    evaluate_request_with_method(state, page_id, res_type, source_uri, request_uri, "get")
}

pub fn evaluate_request_with_method(
    state: &Arc<RwLock<SharedShieldState>>,
    page_id: u64,
    res_type: &str,
    source_uri: &str,
    request_uri: &str,
    method: &str,
) -> RequestDecision {
    if request_uri.is_empty() {
        return RequestDecision::Allow {
            send_gpc_dnt: false,
        };
    }

    let guard = match state.read() {
        Ok(g) => g,
        Err(_) => {
            return RequestDecision::Allow {
                send_gpc_dnt: false,
            };
        }
    };

    let page_host = guard
        .page_host(page_id)
        .or_else(|| extract_host(source_uri))
        .or_else(|| extract_host(request_uri));

    let shields_on = guard.config.is_shields_enabled_for(page_host.as_deref());
    let send_gpc = guard.config.send_gpc_dnt;
    let strip_params = guard.config.strip_tracking_params;
    let upgrade_https = guard.config.upgrade_https;
    let block_3p_scripts = guard.config.block_third_party_scripts;
    let block_remote_fonts = guard.config.block_remote_fonts;

    let mut rewritten: Option<String> = None;

    if shields_on {
        let outcome = guard
            .engine
            .check_network(request_uri, source_uri, res_type, method);
        if outcome.matched {
            guard.record_blocked(page_id, request_uri, res_type, outcome.filter);
            if let Some(redirect_uri) = outcome.redirect {
                return RequestDecision::Redirect {
                    url: redirect_uri,
                    send_gpc_dnt: send_gpc,
                };
            }
            return RequestDecision::Block;
        }

        if let Some(rewritten_by_rule) = outcome.rewritten_url {
            rewritten = Some(rewritten_by_rule);
        }

        // uBO Medium-Mode: Block unmatched 3rd-party scripts or remote fonts when enabled
        if block_3p_scripts
            && res_type == "script"
            && is_third_party_host(request_uri, page_host.as_deref())
        {
            guard.record_blocked(
                page_id,
                request_uri,
                res_type,
                Some("uBO Medium Mode: 3p-script".to_string()),
            );
            return RequestDecision::Block;
        }
        if block_remote_fonts
            && res_type == "font"
            && is_third_party_host(request_uri, page_host.as_deref())
        {
            guard.record_blocked(
                page_id,
                request_uri,
                res_type,
                Some("uBO: block-remote-font".to_string()),
            );
            return RequestDecision::Block;
        }
    }

    // Privacy URL rewrites (composing uBO $removeparam with tracking param stripping + HTTPS upgrade)
    if shields_on && strip_params {
        let base = rewritten.as_deref().unwrap_or(request_uri);
        if let Some(stripped) = strip_tracking_params(base) {
            rewritten = Some(stripped);
        }
    }
    if shields_on && upgrade_https {
        let base = rewritten.as_deref().unwrap_or(request_uri);
        if let Some(upgraded) = maybe_upgrade_https(base) {
            rewritten = Some(upgraded);
        }
    }

    if let Some(new_uri) = rewritten {
        return RequestDecision::Redirect {
            url: new_uri,
            send_gpc_dnt: send_gpc,
        };
    }

    RequestDecision::Allow {
        send_gpc_dnt: send_gpc,
    }
}

pub fn process_request_line(line: &str, state: &Arc<RwLock<SharedShieldState>>) -> String {
    let mut parts = line.splitn(4, '\t');
    let page_id: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let res_type = parts.next().unwrap_or("other");
    let source_uri = parts.next().unwrap_or("");
    let request_uri = parts.next().unwrap_or("");

    evaluate_request(state, page_id, res_type, source_uri, request_uri).to_wire_line()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ipc_blocks_ads_and_medium_mode_and_strips_utm() {
        let mut cfg = BrowserConfig::default();
        cfg.block_third_party_scripts = true;
        let engine = ShieldEngine::build_fresh(&cfg, 1);
        let state = Arc::new(RwLock::new(SharedShieldState::new(cfg, engine)));

        // $redirect=noopjs returns R\tdata:...
        let redirect_resp = process_request_line(
            "7\tscript\thttps://example.com/\thttps://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            &state,
        );
        assert!(redirect_resp.starts_with("R\tdata:application/javascript"));

        // Direct block
        let block_resp = process_request_line(
            "7\tscript\thttps://example.com/\thttps://static.ads-twitter.com/uwt.js",
            &state,
        );
        assert_eq!(block_resp, "B\n");

        // uBO Medium mode blocks unknown 3rd-party script
        let medium_resp = process_request_line(
            "7\tscript\thttps://example.com/\thttps://cdn.thirdparty.net/widget.js",
            &state,
        );
        assert_eq!(medium_resp, "B\n");

        // First-party script allowed
        let first_party = process_request_line(
            "7\tscript\thttps://example.com/\thttps://example.com/main.js",
            &state,
        );
        assert_eq!(first_party, "A1\n");

        // Tracking params stripped
        let strip_resp = process_request_line(
            "7\tdocument\thttps://example.com/\thttps://news.example.org/post?id=1&utm_source=fb&fbclid=99",
            &state,
        );
        assert_eq!(strip_resp, "R\thttps://news.example.org/post?id=1\n");
    }

    #[test]
    fn test_psl_third_party_detection() {
        assert!(!is_third_party_host(
            "https://cdn.example.co.uk/app.js",
            Some("www.example.co.uk")
        ));
        assert!(is_third_party_host(
            "https://b.blogspot.com/tracker.js",
            Some("a.blogspot.com")
        ));
        assert!(is_third_party_host(
            "https://evil.example.co.uk/ad.js",
            Some("other.co.uk")
        ));
    }
}
