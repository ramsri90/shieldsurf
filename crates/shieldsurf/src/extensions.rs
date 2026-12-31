use crate::config::BrowserConfig;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionEntry {
    pub id: String,
    pub name: String,
    pub file_name: String,
    #[serde(default)]
    pub css_file_name: Option<String>,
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
            css_file_name: None,
            kind: "css".to_string(),
            enabled: false,
            description: "Applies a subtle dark filter to bright websites.".to_string(),
        },
        ExtensionEntry {
            id: "builtin_yt_clean".to_string(),
            name: "YouTube Distraction-Free".to_string(),
            file_name: "".to_string(),
            css_file_name: None,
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
            let path = validate_extension_file_name(&extensions_dir(), &ext.file_name).ok()?;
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
        css_file_name: None,
        kind,
        enabled: true,
        description: "Installed user extension".to_string(),
    })
}

fn validate_extension_file_name(base_dir: &Path, file_name: &str) -> Result<PathBuf, String> {
    if file_name.is_empty()
        || file_name.contains('\0')
        || file_name.contains('/')
        || file_name.contains('\\')
        || file_name.contains("..")
    {
        return Err(format!("Rejected invalid extension file name: {file_name}"));
    }
    let rel = Path::new(file_name);
    if rel.is_absolute() || rel.has_root() {
        return Err(format!("Rejected absolute extension file name: {file_name}"));
    }
    if rel.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err(format!("Rejected unsafe extension file name: {file_name}"));
    }
    let canon_base = fs::canonicalize(base_dir)
        .map_err(|e| format!("Failed to resolve extensions dir: {e}"))?;
    let canon_target = fs::canonicalize(base_dir.join(rel))
        .map_err(|e| format!("Failed to resolve extension file {file_name}: {e}"))?;
    if !canon_target.starts_with(&canon_base) {
        return Err(format!(
            "Rejected extension file escaping extensions directory: {file_name}"
        ));
    }
    Ok(canon_target)
}

fn validate_content_script_path(src_dir: &Path, canon_src_dir: &Path, rel: &str) -> Result<Option<PathBuf>, String> {
    if rel.is_empty() || rel.contains('\0') {
        return Err(format!("Rejected invalid content script path: {rel}"));
    }
    if rel.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(format!("Rejected path traversal in content_scripts: {rel}"));
    }
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() || rel_path.has_root() {
        return Err(format!("Rejected absolute path in content_scripts: {rel}"));
    }
    if rel_path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err(format!("Rejected unsafe path in content_scripts: {rel}"));
    }

    let joined = src_dir.join(rel_path);
    if !joined.exists() {
        return Ok(None);
    }
    let canon_target = fs::canonicalize(&joined)
        .map_err(|e| format!("Failed to resolve content script path '{rel}': {e}"))?;
    if !canon_target.starts_with(canon_src_dir) {
        return Err(format!(
            "Rejected content script path escaping extension directory: {rel}"
        ));
    }
    Ok(Some(canon_target))
}

/// Imports an unpacked Chrome / Brave extension folder containing `manifest.json`,
/// bundling its declared `content_scripts` JS/CSS files for injection in ShieldSurf.
pub fn install_unpacked_extension_dir(src_dir: &Path) -> Result<ExtensionEntry, String> {
    install_unpacked_extension_dir_into(src_dir, &extensions_dir())
}

fn install_unpacked_extension_dir_into(
    src_dir: &Path,
    dest_dir: &Path,
) -> Result<ExtensionEntry, String> {
    let canon_src_dir = fs::canonicalize(src_dir)
        .map_err(|e| format!("Cannot resolve extension directory: {e}"))?;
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
                    if let Some(path) = validate_content_script_path(src_dir, &canon_src_dir, rel)? {
                        if let Ok(code) = fs::read_to_string(path) {
                            js_bundle.push_str(&code);
                            js_bundle.push('\n');
                        }
                    }
                }
            }
            if let Some(css_list) = cs.get("css").and_then(|v| v.as_array()) {
                for rel in css_list.iter().filter_map(|v| v.as_str()) {
                    if let Some(path) = validate_content_script_path(src_dir, &canon_src_dir, rel)? {
                        if let Ok(code) = fs::read_to_string(path) {
                            css_bundle.push_str(&code);
                            css_bundle.push('\n');
                        }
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
    fs::create_dir_all(dest_dir).map_err(|e| format!("Failed to create extensions dir: {e}"))?;

    let (file_name, css_file_name, kind) = if !js_bundle.is_empty() {
        let fname = format!("{id}.js");
        fs::write(dest_dir.join(&fname), js_bundle)
            .map_err(|e| format!("Failed to write bundled JS: {e}"))?;
        let css_opt = if !css_bundle.is_empty() {
            let cname = format!("{id}.css");
            fs::write(dest_dir.join(&cname), css_bundle)
                .map_err(|e| format!("Failed to write bundled CSS: {e}"))?;
            Some(cname)
        } else {
            None
        };
        (fname, css_opt, "js".to_string())
    } else {
        let fname = format!("{id}.css");
        fs::write(dest_dir.join(&fname), css_bundle)
            .map_err(|e| format!("Failed to write bundled CSS: {e}"))?;
        (fname, None, "css".to_string())
    };

    Ok(ExtensionEntry {
        id,
        name,
        file_name,
        css_file_name,
        kind,
        enabled: true,
        description,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "shieldsurf_ext_test_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_reject_parent_traversal_in_manifest() {
        let root = temp_test_dir("traversal");
        let ext_dir = root.join("ext");
        let dest_dir = root.join("dest");
        fs::create_dir_all(&ext_dir).unwrap();
        fs::write(root.join("outside.js"), "alert('escaped');").unwrap();
        fs::write(
            ext_dir.join("manifest.json"),
            r#"{"name":"BadExt","content_scripts":[{"js":["../outside.js"]}]}"#,
        )
        .unwrap();

        let err = install_unpacked_extension_dir_into(&ext_dir, &dest_dir).unwrap_err();
        assert!(err.contains("outside.js"), "unexpected error: {err}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_reject_absolute_path_in_manifest() {
        let root = temp_test_dir("absolute");
        let ext_dir = root.join("ext");
        let dest_dir = root.join("dest");
        fs::create_dir_all(&ext_dir).unwrap();
        let outside_file = root.join("secret.js");
        fs::write(&outside_file, "alert('secret');").unwrap();
        let manifest = serde_json::json!({
            "name": "AbsExt",
            "content_scripts": [{ "js": [outside_file.to_string_lossy()] }]
        });
        fs::write(ext_dir.join("manifest.json"), manifest.to_string()).unwrap();

        let err = install_unpacked_extension_dir_into(&ext_dir, &dest_dir).unwrap_err();
        assert!(err.contains("Rejected"), "unexpected error: {err}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_allow_valid_relative_content_script() {
        let root = temp_test_dir("valid");
        let ext_dir = root.join("ext");
        let dest_dir = root.join("dest");
        fs::create_dir_all(&ext_dir).unwrap();
        fs::write(ext_dir.join("content.js"), "console.log('ok');").unwrap();
        fs::write(
            ext_dir.join("manifest.json"),
            r#"{"name":"GoodExt","content_scripts":[{"js":["content.js"]}]}"#,
        )
        .unwrap();

        let entry = install_unpacked_extension_dir_into(&ext_dir, &dest_dir)
            .expect("valid relative content.js should succeed");
        assert_eq!(entry.name, "GoodExt");
        assert_eq!(entry.kind, "js");
        let bundled = fs::read_to_string(dest_dir.join(&entry.file_name)).unwrap();
        assert!(bundled.contains("console.log('ok');"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_install_unpacked_extension_keeps_both_js_and_css() {
        let root = temp_test_dir("both_js_css");
        let ext_dir = root.join("ext");
        let dest_dir = root.join("dest");
        fs::create_dir_all(&ext_dir).unwrap();
        fs::write(ext_dir.join("content.js"), "console.log('js');").unwrap();
        fs::write(ext_dir.join("style.css"), "body { color: red; }").unwrap();
        fs::write(
            ext_dir.join("manifest.json"),
            r#"{"name":"BothExt","content_scripts":[{"js":["content.js"],"css":["style.css"]}]}"#,
        )
        .unwrap();

        let entry = install_unpacked_extension_dir_into(&ext_dir, &dest_dir)
            .expect("valid JS+CSS extension should succeed");
        assert_eq!(entry.kind, "js");
        let css_name = entry.css_file_name.expect("css_file_name must be preserved");
        assert!(fs::read_to_string(dest_dir.join(&entry.file_name))
            .unwrap()
            .contains("console.log('js');"));
        assert!(fs::read_to_string(dest_dir.join(&css_name))
            .unwrap()
            .contains("color: red"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_validate_extension_file_name_rejects_traversal() {
        let root = temp_test_dir("fname");
        assert!(validate_extension_file_name(&root, "../evil.js").is_err());
        assert!(validate_extension_file_name(&root, "sub/evil.js").is_err());
        assert!(validate_extension_file_name(&root, "sub\\evil.js").is_err());
        assert!(validate_extension_file_name(&root, "/etc/passwd").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}

