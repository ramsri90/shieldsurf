use crate::config::BrowserConfig;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(windows)]
const DPAPI_MAGIC: &[u8] = b"SSDPAPI1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordEntry {
    pub host: String,
    pub username: String,
    pub password: String,
}

pub fn passwords_path() -> PathBuf {
    BrowserConfig::data_dir().join("passwords.json")
}

#[cfg(windows)]
mod dpapi {
    use super::DPAPI_MAGIC;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    struct LocalFreeGuard(*mut u8);

    impl Drop for LocalFreeGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = LocalFree(Some(HLOCAL(self.0 as _)));
                }
            }
        }
    }

    pub fn encrypt(plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let len = u32::try_from(plaintext.len()).map_err(|_| "Password store too large".to_string())?;
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: len,
            pbData: plaintext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptProtectData(
                &in_blob,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        }
        .map_err(|e| format!("DPAPI CryptProtectData failed: {e}"))?;
        let _guard = LocalFreeGuard(out_blob.pbData);

        let cipher = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
        let mut out = Vec::with_capacity(DPAPI_MAGIC.len() + cipher.len());
        out.extend_from_slice(DPAPI_MAGIC);
        out.extend_from_slice(cipher);
        Ok(out)
    }

    pub fn decrypt(blob: &[u8]) -> Result<Vec<u8>, String> {
        let cipher = blob
            .strip_prefix(DPAPI_MAGIC)
            .ok_or_else(|| "Missing DPAPI header".to_string())?;
        let len = u32::try_from(cipher.len()).map_err(|_| "Encrypted password store too large".to_string())?;
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: len,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptUnprotectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        }
        .map_err(|e| format!("DPAPI CryptUnprotectData failed: {e}"))?;
        let _guard = LocalFreeGuard(out_blob.pbData);

        let plain = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
        Ok(plain.to_vec())
    }
}

#[cfg(unix)]
pub fn load_passwords_from(path: &Path) -> Vec<PasswordEntry> {
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(list) = serde_json::from_str::<Vec<PasswordEntry>>(&text) {
            return list;
        }
    }
    Vec::new()
}

#[cfg(unix)]
pub fn save_passwords_to(path: &Path, list: &[PasswordEntry]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let _ = fs::write(path, json);
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
}

#[cfg(windows)]
pub fn load_passwords_from(path: &Path) -> Vec<PasswordEntry> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            eprintln!("Warning: Failed to read password store {}: {e}", path.display());
            return Vec::new();
        }
    };

    if bytes.starts_with(DPAPI_MAGIC) {
        let plain = match dpapi::decrypt(&bytes) {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "Warning: Failed to decrypt password store {} (file left untouched): {e}",
                    path.display()
                );
                return Vec::new();
            }
        };
        match serde_json::from_slice::<Vec<PasswordEntry>>(&plain) {
            Ok(list) => return list,
            Err(e) => {
                eprintln!(
                    "Warning: Failed to parse decrypted password store {} (file left untouched): {e}",
                    path.display()
                );
                return Vec::new();
            }
        }
    }

    if bytes.starts_with(b"[") {
        match serde_json::from_slice::<Vec<PasswordEntry>>(&bytes) {
            Ok(list) => {
                // Safe one-time migration from legacy plaintext JSON to DPAPI-encrypted blob.
                save_passwords_to(path, &list);
                return list;
            }
            Err(e) => {
                eprintln!(
                    "Warning: Failed to parse legacy plaintext password store {} (file left untouched): {e}",
                    path.display()
                );
                return Vec::new();
            }
        }
    }

    eprintln!(
        "Warning: Unrecognized password store format in {} (file left untouched).",
        path.display()
    );
    Vec::new()
}

#[cfg(windows)]
pub fn save_passwords_to(path: &Path, list: &[PasswordEntry]) {
    if let Some(parent) = path.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            eprintln!("Warning: Failed to create password store directory {}: {e}", parent.display());
            return;
        }
    }
    let json = match serde_json::to_vec_pretty(list) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("Warning: Failed to serialize password store: {e}");
            return;
        }
    };
    let encrypted = match dpapi::encrypt(&json) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("Warning: Failed to encrypt password store: {e}");
            return;
        }
    };
    if let Err(e) = fs::write(path, encrypted) {
        eprintln!("Warning: Failed to write password store {}: {e}", path.display());
    }
}

pub fn load_passwords() -> Vec<PasswordEntry> {
    load_passwords_from(&passwords_path())
}

pub fn save_passwords(list: &[PasswordEntry]) {
    save_passwords_to(&passwords_path(), list);
}

pub fn upsert_password(host: &str, username: &str, password: &str) {
    if host.trim().is_empty() || password.is_empty() {
        return;
    }
    let mut list = load_passwords();
    if let Some(existing) = list
        .iter_mut()
        .find(|p| p.host == host && p.username == username)
    {
        existing.password = password.to_string();
    } else {
        list.push(PasswordEntry {
            host: host.to_string(),
            username: username.to_string(),
            password: password.to_string(),
        });
    }
    save_passwords(&list);
}

pub fn passwords_for_host(host: &str) -> Vec<PasswordEntry> {
    load_passwords()
        .into_iter()
        .filter(|p| p.host == host)
        .collect()
}

pub fn password_capture_script() -> &'static str {
    r#"(()=>{
if(window.__shieldPwHooked)return;
window.__shieldPwHooked=true;
document.addEventListener('submit',(ev)=>{
  try{
    const form=ev.target;
    if(!form||!form.querySelector)return;
    const pw=form.querySelector('input[type="password"]');
    if(!pw||!pw.value)return;
    const user=form.querySelector('input[type="email"],input[type="text"],input[name*="user" i],input[name*="email" i],input[name*="login" i]');
    const payload=JSON.stringify({
      host:location.hostname,
      username:(user&&user.value)||'',
      password:pw.value
    });
    if(window.webkit&&window.webkit.messageHandlers&&window.webkit.messageHandlers.shieldPassword){
      window.webkit.messageHandlers.shieldPassword.postMessage(payload);
    }else if(window.chrome&&window.chrome.webview){
      window.chrome.webview.postMessage(JSON.stringify({type:'shieldPassword',host:location.hostname,username:(user&&user.value)||'',password:pw.value}));
    }
  }catch(_){}
},true);
})();"#
}

pub fn password_autofill_script(username: &str, password: &str) -> String {
    let u = serde_json::to_string(username).unwrap_or_else(|_| "\"\"".to_string());
    let p = serde_json::to_string(password).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(()=>{{
const pw=document.querySelector('input[type="password"]');
if(!pw)return;
const user=document.querySelector('input[type="email"],input[name*="user" i],input[name*="email" i],input[name*="login" i]');
if(user&&!user.value){{user.value={u};user.dispatchEvent(new Event('input',{{bubbles:true}}));}}
if(!pw.value){{pw.value={p};pw.dispatchEvent(new Event('input',{{bubbles:true}}));}}
}})();"#
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "shieldsurf_pw_test_{tag}_{}_{}",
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
    fn test_dpapi_round_trip() {
        let dir = temp_test_dir("roundtrip");
        let path = dir.join("passwords.json");
        let entries = vec![PasswordEntry {
            host: "example.com".to_string(),
            username: "alice@example.com".to_string(),
            password: "s3cr3t-password!".to_string(),
        }];

        save_passwords_to(&path, &entries);
        let raw = fs::read(&path).unwrap();
        assert!(raw.starts_with(DPAPI_MAGIC), "expected SSDPAPI1 header");
        assert!(
            !raw.windows(b"s3cr3t-password!".len())
                .any(|w| w == b"s3cr3t-password!"),
            "plaintext password must not appear on disk"
        );

        let loaded = load_passwords_from(&path);
        assert_eq!(loaded, entries);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_legacy_plaintext_migrates_to_dpapi() {
        let dir = temp_test_dir("migrate");
        let path = dir.join("passwords.json");
        let entries = vec![PasswordEntry {
            host: "legacy.example".to_string(),
            username: "bob".to_string(),
            password: "legacy-plaintext-secret".to_string(),
        }];
        let legacy_json = serde_json::to_string_pretty(&entries).unwrap();
        assert!(legacy_json.starts_with('['));
        fs::write(&path, &legacy_json).unwrap();

        let loaded = load_passwords_from(&path);
        assert_eq!(loaded, entries);

        let migrated_raw = fs::read(&path).unwrap();
        assert!(
            migrated_raw.starts_with(DPAPI_MAGIC),
            "expected legacy file to be re-saved with SSDPAPI1 header"
        );
        assert!(
            !migrated_raw
                .windows(b"legacy-plaintext-secret".len())
                .any(|w| w == b"legacy-plaintext-secret"),
            "legacy plaintext must not remain on disk after migration"
        );

        let reloaded = load_passwords_from(&path);
        assert_eq!(reloaded, entries);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_corrupt_file_not_deleted() {
        let dir = temp_test_dir("corrupt");
        let path = dir.join("passwords.json");
        let garbage = b"SSDPAPI1not-valid-ciphertext";
        fs::write(&path, garbage).unwrap();

        let loaded = load_passwords_from(&path);
        assert!(loaded.is_empty());
        assert_eq!(fs::read(&path).unwrap(), garbage);

        let _ = fs::remove_dir_all(&dir);
    }
}
