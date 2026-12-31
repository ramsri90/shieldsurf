use base64::Engine as _;
use serde::Deserialize;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
};
use windows::Win32::System::Com::IStream;
use windows::Win32::UI::Shell::SHCreateMemStream;

use crate::adblock_engine::CosmeticPayload;
use crate::privacy::extract_host;

/// Maps WebView2 `COREWEBVIEW2_WEB_RESOURCE_CONTEXT` to uBO/adblock-rust resource types.
pub fn map_resource_context(ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
        "document"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET {
        "stylesheet"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE {
        "image"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
        "font"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
        "script"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
    {
        "xhr"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA {
        "media"
    } else {
        "other"
    }
}

/// Decodes a `data:` URI (used by uBO `$redirect=...`) into `(content_type, raw_bytes)`.
pub fn decode_data_uri(uri: &str) -> Option<(String, Vec<u8>)> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let is_base64 = meta.ends_with(";base64") || meta == "base64";
    let mime = meta
        .strip_suffix(";base64")
        .unwrap_or(meta)
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    let content_type = if mime.is_empty() {
        "text/plain".to_string()
    } else {
        mime.to_string()
    };

    let bytes = if is_base64 {
        base64::engine::general_purpose::STANDARD
            .decode(payload.trim())
            .ok()?
    } else {
        percent_decode_bytes(payload)
    };
    Some((content_type, bytes))
}

fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let src = input.as_bytes();
    let mut out = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        if src[i] == b'%' && i + 2 < src.len() {
            if let Ok(hex) = std::str::from_utf8(&src[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(src[i]);
        i += 1;
    }
    out
}

/// Creates an `IStream` backed by an in-memory buffer for `CreateWebResourceResponse`.
pub fn bytes_to_istream(bytes: &[u8]) -> Option<IStream> {
    if bytes.is_empty() {
        return unsafe { SHCreateMemStream(None) };
    }
    unsafe { SHCreateMemStream(Some(bytes)) }
}

/// Builds a self-contained JS script that injects cosmetic CSS and runs scriptlets/procedural JS.
pub fn build_cosmetic_injection_script(
    payload: &CosmeticPayload,
    extra_yt_script: Option<&str>,
) -> String {
    let mut out = String::new();
    if !payload.css.is_empty() {
        let css_json = serde_json::to_string(&payload.css).unwrap_or_else(|_| "\"\"".to_string());
        out.push_str(&format!(
            "(()=>{{const apply=()=>{{try{{const id='shieldsurf-cosmetic-style';let s=document.getElementById(id);if(!s){{s=document.createElement('style');s.id=id;const root=document.head||document.documentElement;if(!root)return false;root.appendChild(s);}}s.textContent={css_json};return true;}}catch(_){{return false;}}}};if(!apply()){{document.addEventListener('DOMContentLoaded',apply,{{once:true}});}}}})();\n"
        ));
    }
    if !payload.script.is_empty() {
        out.push_str(&payload.script);
        out.push('\n');
    }
    if let Some(yt) = extra_yt_script {
        if !yt.is_empty() {
            out.push_str(yt);
            out.push('\n');
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidatedWebMessage {
    UboPickerRule(String),
}

#[derive(Deserialize)]
struct RawWebMessage {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    selector: String,
}

/// Strictly validates untrusted `WebMessageReceived` payloads from web pages.
/// Pages can ONLY submit a `uboPicker` rule matching their own host; all other
/// message types (settings, passwords, config, arbitrary commands) are rejected.
pub fn validate_web_message(
    source_url: &str,
    page_url: &str,
    raw_json: &str,
) -> Result<ValidatedWebMessage, &'static str> {
    if raw_json.len() > 4096 {
        return Err("message too large");
    }
    if !(source_url.starts_with("http://") || source_url.starts_with("https://")) {
        return Err("disallowed source scheme");
    }
    let src_host = extract_host(source_url).ok_or("missing source host")?;
    let page_host = extract_host(page_url).ok_or("missing page host")?;
    if !src_host.eq_ignore_ascii_case(&page_host) {
        return Err("cross-origin web message rejected");
    }

    let parsed: RawWebMessage =
        serde_json::from_str(raw_json).map_err(|_| "invalid json message")?;

    match parsed.kind.as_str() {
        "uboPicker" => {
            let rule = parsed.selector.trim();
            if rule.is_empty() || rule.len() > 1024 {
                return Err("invalid picker rule length");
            }
            if rule.chars().any(|c| c == '\r' || c == '\n' || c.is_control()) {
                return Err("control chars disallowed in rule");
            }
            let (rule_host, css_sel) = rule.split_once("##").ok_or("missing ## delimiter")?;
            if !rule_host.eq_ignore_ascii_case(&src_host) || css_sel.trim().is_empty() {
                return Err("picker rule host mismatch");
            }
            Ok(ValidatedWebMessage::UboPickerRule(rule.to_string()))
        }
        _ => Err("unknown or privileged message type rejected"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_data_uri_base64_and_plain() {
        let (ct, bytes) =
            decode_data_uri("data:application/javascript;base64,KCgpPT57fSkoKTs=").unwrap();
        assert_eq!(ct, "application/javascript");
        assert_eq!(bytes, b"(()=>{})();");

        let (ct2, bytes2) = decode_data_uri("data:text/plain;charset=utf-8,hello%20world").unwrap();
        assert_eq!(ct2, "text/plain");
        assert_eq!(bytes2, b"hello world");
    }

    #[test]
    fn test_validate_web_message_blocks_settings_passwords_and_cross_origin() {
        // Rejects attempts to access settings or passwords
        assert!(validate_web_message(
            "https://evil.example/page",
            "https://evil.example/page",
            r#"{"type":"getSettings"}"#
        )
        .is_err());
        assert!(validate_web_message(
            "https://evil.example/page",
            "https://evil.example/page",
            r#"{"type":"shieldPassword","host":"evil.example","password":"123"}"#
        )
        .is_err());
        // Rejects cross-origin spoofing
        assert!(validate_web_message(
            "https://other.example/frame",
            "https://victim.example/",
            r#"{"type":"uboPicker","selector":"victim.example##.ad"}"#
        )
        .is_err());
        // Rejects mismatched rule host
        assert!(validate_web_message(
            "https://evil.example/",
            "https://evil.example/",
            r#"{"type":"uboPicker","selector":"google.com##body"}"#
        )
        .is_err());
        // Rejects non-http(s) source
        assert!(validate_web_message(
            "file:///C:/test.html",
            "file:///C:/test.html",
            r###"{"type":"uboPicker","selector":"##.ad"}"###
        )
        .is_err());
        // Accepts valid same-origin uboPicker rule
        let ok = validate_web_message(
            "https://news.example/article",
            "https://news.example/article",
            r#"{"type":"uboPicker","selector":"news.example##.banner-ad"}"#,
        )
        .unwrap();
        assert_eq!(
            ok,
            ValidatedWebMessage::UboPickerRule("news.example##.banner-ad".to_string())
        );
    }
}
