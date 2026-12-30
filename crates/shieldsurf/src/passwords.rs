use crate::config::BrowserConfig;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordEntry {
    pub host: String,
    pub username: String,
    pub password: String,
}

pub fn passwords_path() -> PathBuf {
    BrowserConfig::data_dir().join("passwords.json")
}

pub fn load_passwords() -> Vec<PasswordEntry> {
    let path = passwords_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(list) = serde_json::from_str::<Vec<PasswordEntry>>(&text) {
            return list;
        }
    }
    Vec::new()
}

pub fn save_passwords(list: &[PasswordEntry]) {
    let path = passwords_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let _ = fs::write(&path, json);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
    }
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
