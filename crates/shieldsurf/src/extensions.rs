use crate::config::BrowserConfig;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionEntry {
    pub id: String,
    pub name: String,
    pub file_name: String,
    pub kind: String, // "js" or "css"
    pub enabled: bool,
    pub description: String,
}

pub fn extensions_dir() -> PathBuf {
    BrowserConfig::data_dir().join("extensions")
}

pub fn manifest_path() -> PathBuf {
    extensions_dir().join("manifest.json")
}

pub fn default_extensions() -> Vec<ExtensionEntry> {
    vec![
        ExtensionEntry {
            id: "builtin_dark_reader".to_string(),
            name: "Auto Dark Pages".to_string(),
            file_name: "".to_string(),
            kind: "css".to_string(),
            enabled: false,
            description: "Applies a subtle dark filter to bright websites.".to_string(),
        },
        ExtensionEntry {
            id: "builtin_yt_clean".to_string(),
            name: "YouTube Distraction-Free".to_string(),
            file_name: "".to_string(),
            kind: "css".to_string(),
            enabled: false,
            description: "Hides YouTube home feed recommendations & Shorts shelves.".to_string(),
        },
    ]
}

pub fn load_extensions() -> Vec<ExtensionEntry> {
    let path = manifest_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(list) = serde_json::from_str::<Vec<ExtensionEntry>>(&text) {
            return list;
        }
    }
    default_extensions()
}

pub fn save_extensions(list: &[ExtensionEntry]) {
    let dir = extensions_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let _ = fs::write(manifest_path(), json);
    }
}

pub fn read_extension_payload(ext: &ExtensionEntry) -> Option<String> {
    if !ext.enabled {
        return None;
    }
    match ext.id.as_str() {
        "builtin_dark_reader" => Some(
            "html { filter: invert(0.88) hue-rotate(180deg); background: #111 !important; } \
             img, video, picture, canvas, svg { filter: invert(1) hue-rotate(180deg); }"
                .to_string(),
        ),
        "builtin_yt_clean" => Some(
            "ytd-rich-section-renderer, ytd-reel-shelf-renderer, #related { display: none !important; }"
                .to_string(),
        ),
        _ => {
            if ext.file_name.is_empty() {
                return None;
            }
            let path = extensions_dir().join(&ext.file_name);
            fs::read_to_string(path).ok()
        }
    }
}

pub fn install_extension_from_file(src: &std::path::Path) -> Result<ExtensionEntry, String> {
    let file_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid file name".to_string())?
        .to_string();
    let kind = if file_name.ends_with(".css") {
        "css".to_string()
    } else if file_name.ends_with(".js") {
        "js".to_string()
    } else {
        return Err("Only .user.js, .js, and .css extensions are supported.".to_string());
    };
    let dir = extensions_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create extensions dir: {e}"))?;
    let dest = dir.join(&file_name);
    fs::copy(src, &dest).map_err(|e| format!("Failed to copy extension: {e}"))?;
    let id = format!(
        "ext_{}",
        file_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>()
    );
    let name = file_name
        .trim_end_matches(".user.js")
        .trim_end_matches(".js")
        .trim_end_matches(".css")
        .replace(['_', '-'], " ");
    Ok(ExtensionEntry {
        id,
        name,
        file_name,
        kind,
        enabled: true,
        description: "Installed user extension".to_string(),
    })
}

/// Imports an unpacked Chrome / Brave extension folder containing `manifest.json`,
/// bundling its declared `content_scripts` JS/CSS files for injection in ShieldSurf.
pub fn install_unpacked_extension_dir(src_dir: &std::path::Path) -> Result<ExtensionEntry, String> {
    let manifest_file = src_dir.join("manifest.json");
    let raw = fs::read_to_string(&manifest_file)
        .map_err(|_| "Selected folder does not contain a Chrome/Brave manifest.json".to_string())?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid manifest.json: {e}"))?;

    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("Imported Extension")
        .to_string();
    let description = val
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("Imported from Chrome/Brave unpacked folder")
        .to_string();

    let mut js_bundle = String::new();
    let mut css_bundle = String::new();

    if let Some(scripts) = val.get("content_scripts").and_then(|v| v.as_array()) {
        for cs in scripts {
            if let Some(js_list) = cs.get("js").and_then(|v| v.as_array()) {
                for rel in js_list.iter().filter_map(|v| v.as_str()) {
                    if let Ok(code) = fs::read_to_string(src_dir.join(rel)) {
                        js_bundle.push_str(&code);
                        js_bundle.push('\n');
                    }
                }
            }
            if let Some(css_list) = cs.get("css").and_then(|v| v.as_array()) {
                for rel in css_list.iter().filter_map(|v| v.as_str()) {
                    if let Ok(code) = fs::read_to_string(src_dir.join(rel)) {
                        css_bundle.push_str(&code);
                        css_bundle.push('\n');
                    }
                }
            }
        }
    }

    if js_bundle.is_empty() && css_bundle.is_empty() {
        return Err("No content_scripts (.js or .css) found in manifest.json".to_string());
    }

    let safe_id: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    let id = format!("chrome_{safe_id}");
    let dir = extensions_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create extensions dir: {e}"))?;

    let (file_name, kind) = if !js_bundle.is_empty() {
        let fname = format!("{id}.js");
        fs::write(dir.join(&fname), js_bundle)
            .map_err(|e| format!("Failed to write bundled JS: {e}"))?;
        (fname, "js".to_string())
    } else {
        let fname = format!("{id}.css");
        fs::write(dir.join(&fname), css_bundle)
            .map_err(|e| format!("Failed to write bundled CSS: {e}"))?;
        (fname, "css".to_string())
    };

    Ok(ExtensionEntry {
        id,
        name,
        file_name,
        kind,
        enabled: true,
        description,
    })
}

