use crate::config::SearchEngine;
use url::Url;

const TRACKING_PARAMS: &[&str] = &[
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_term",
    "utm_content",
    "utm_id",
    "utm_source_platform",
    "utm_creative_format",
    "utm_marketing_tactic",
    "fbclid",
    "gclid",
    "gbraid",
    "wbraid",
    "dclid",
    "msclkid",
    "yclid",
    "mc_cid",
    "mc_eid",
    "igshid",
    "igsh",
    "_hsenc",
    "_hsmi",
    "hsCtaTracking",
    "mkt_tok",
    "vero_id",
    "oly_enc_id",
    "oly_anon_id",
    "ref_src",
    "ref_url",
    "spm",
    "wickedid",
    "rb_clickid",
    "s_cid",
    "zanpid",
];

pub fn extract_host(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url).ok()?;
    parsed.host_str().map(|h| h.to_ascii_lowercase())
}

pub fn strip_tracking_params(raw_url: &str) -> Option<String> {
    let mut parsed = Url::parse(raw_url).ok()?;
    if parsed.query().is_none() {
        return None;
    }

    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    let mut changed = false;
    let kept: Vec<(String, String)> = pairs
        .into_iter()
        .filter(|(k, _)| {
            let lower = k.to_ascii_lowercase();
            let is_tracker = lower.starts_with("utm_")
                || TRACKING_PARAMS
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&lower));
            if is_tracker {
                changed = true;
                false
            } else {
                true
            }
        })
        .collect();

    if !changed {
        return None;
    }

    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut serializer = parsed.query_pairs_mut();
        serializer.clear();
        for (k, v) in kept {
            serializer.append_pair(&k, &v);
        }
        drop(serializer);
    }

    Some(parsed.to_string())
}

pub fn maybe_upgrade_https(raw_url: &str) -> Option<String> {
    if !raw_url.starts_with("http://") {
        return None;
    }
    let mut parsed = Url::parse(raw_url).ok()?;
    let host = parsed.host_str()?;
    if host == "localhost" || host == "127.0.0.1" || host == "[::1]" || host.ends_with(".local") {
        return None;
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return None;
    }
    parsed.set_scheme("https").ok()?;
    Some(parsed.to_string())
}

pub fn resolve_omnibox_input(input: &str, engine: SearchEngine) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "shield://home".to_string();
    }
    if trimmed.starts_with("shield://")
        || trimmed.starts_with("about:")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("file://")
    {
        return trimmed.to_string();
    }

    // Looks like a domain / host:port / localhost
    if !trimmed.contains(' ') {
        let host_candidate = trimmed.split('/').next().unwrap_or(trimmed);
        if host_candidate == "localhost"
            || host_candidate.starts_with("localhost:")
            || host_candidate.contains('.')
            || host_candidate.contains(':')
        {
            if host_candidate.starts_with("localhost")
                || host_candidate.starts_with("127.")
                || host_candidate.starts_with("192.168.")
                || host_candidate.starts_with("10.")
            {
                return format!("http://{trimmed}");
            }
            return format!("https://{trimmed}");
        }
    }

    engine.search_url(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_tracking_params() {
        let u = "https://example.com/article?id=42&utm_source=twitter&fbclid=abc123&gclid=xyz";
        assert_eq!(
            strip_tracking_params(u).as_deref(),
            Some("https://example.com/article?id=42")
        );

        let all_tracking = "https://example.com/?utm_medium=email&mc_eid=999";
        assert_eq!(
            strip_tracking_params(all_tracking).as_deref(),
            Some("https://example.com/")
        );

        let clean = "https://example.com/search?q=rust";
        assert_eq!(strip_tracking_params(clean), None);
    }

    #[test]
    fn test_https_upgrade() {
        assert_eq!(
            maybe_upgrade_https("http://example.com/path").as_deref(),
            Some("https://example.com/path")
        );
        assert_eq!(maybe_upgrade_https("http://localhost:8080/test"), None);
        assert_eq!(maybe_upgrade_https("http://127.0.0.1:3000/"), None);
    }

    #[test]
    fn test_resolve_omnibox() {
        assert_eq!(
            resolve_omnibox_input("example.com", SearchEngine::BraveSearch),
            "https://example.com"
        );
        assert_eq!(
            resolve_omnibox_input("localhost:3000", SearchEngine::BraveSearch),
            "http://localhost:3000"
        );
        assert_eq!(
            resolve_omnibox_input("rust browser adblock", SearchEngine::BraveSearch),
            "https://search.brave.com/search?q=rust+browser+adblock"
        );
        assert_eq!(
            resolve_omnibox_input("rust browser adblock", SearchEngine::DuckDuckGo),
            "https://duckduckgo.com/?q=rust+browser+adblock"
        );
    }
}
