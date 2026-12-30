use crate::ipc::SharedShieldState;
use crate::privacy::extract_host;
use crate::ubo_resources::youtube_adblock_userscript;
use gtk::prelude::*;
use std::sync::{Arc, RwLock};
use std::time::Instant;
use webkit2gtk::{
    AutoplayPolicy, HardwareAccelerationPolicy, LoadEvent, Settings, SettingsExt,
    UserContentInjectedFrames, UserContentManager, UserContentManagerExt, UserScript,
    UserScriptInjectionTime, UserStyleLevel, UserStyleSheet, WebContext, WebView, WebViewExt,
    WebViewSessionState, WebsitePolicies,
};

pub struct TabRecord {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub is_loading: bool,
    pub is_private: bool,
    pub is_sleeping: bool,
    pub progress: f64,
    pub last_active: Instant,
    pub page_id: u64,
    pub web_view: Option<WebView>,
    pub user_content: Option<UserContentManager>,
    pub session_state: Option<WebViewSessionState>,
    pub container: gtk::Box,
    pub tab_button_label: gtk::Label,
    pub tab_widget: gtk::Box,
}

pub fn build_low_memory_settings(_low_memory_mode: bool) -> Settings {
    let settings = Settings::new();
    settings.set_enable_developer_extras(true);
    settings.set_enable_offline_web_application_cache(false);
    settings.set_enable_page_cache(true);
    settings.set_enable_smooth_scrolling(true);
    settings.set_enable_mediasource(true);
    settings.set_enable_webaudio(true);
    settings.set_media_playback_requires_user_gesture(false);
    settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::OnDemand);
    settings
}

pub fn create_webview_for_tab(
    context: &WebContext,
    settings: &Settings,
    is_private: bool,
) -> (WebView, UserContentManager) {
    let ucm = UserContentManager::new();
    let _ = ucm.register_script_message_handler("uboPicker");
    let _ = ucm.register_script_message_handler("shieldPassword");
    let pw_script = UserScript::new(
        crate::passwords::password_capture_script(),
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::End,
        &[],
        &[],
    );
    ucm.add_script(&pw_script);
    let yt_script = UserScript::new(
        youtube_adblock_userscript(),
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::Start,
        &[
            "https://*.youtube.com/*",
            "https://youtube.com/*",
            "https://*.youtube-nocookie.com/*",
        ],
        &[],
    );
    ucm.add_script(&yt_script);
    let policies = WebsitePolicies::builder()
        .autoplay(AutoplayPolicy::Allow)
        .build();
    let webview = WebView::builder()
        .web_context(context)
        .settings(settings)
        .user_content_manager(&ucm)
        .website_policies(&policies)
        .is_ephemeral(is_private)
        .build();
    webview.set_hexpand(true);
    webview.set_vexpand(true);
    (webview, ucm)
}

pub fn apply_cosmetic_filtering(
    webview: &WebView,
    ucm: &UserContentManager,
    url: &str,
    state: &Arc<RwLock<SharedShieldState>>,
) {
    let _ = webview;
    if url.starts_with("shield://") || url.starts_with("about:") || url.is_empty() {
        return;
    }

    let (enabled, payload) = {
        let guard = match state.read() {
            Ok(g) => g,
            Err(_) => return,
        };
        let host = extract_host(url);
        let shields_on = guard.config.is_shields_enabled_for(host.as_deref())
            && guard.config.cosmetic_filtering_enabled;
        if !shields_on {
            (false, None)
        } else {
            (true, Some(guard.cosmetic_for_url_cached(url)))
        }
    };

    ucm.remove_all_style_sheets();
    ucm.remove_all_scripts();
    if !enabled {
        return;
    }

    // Install document-start YouTube ad-stripper when Shields are enabled
    let yt_script = UserScript::new(
        youtube_adblock_userscript(),
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::Start,
        &[
            "https://*.youtube.com/*",
            "https://youtube.com/*",
            "https://*.youtube-nocookie.com/*",
        ],
        &[],
    );
    ucm.add_script(&yt_script);

    if let Some(cosmetic) = payload {
        if !cosmetic.css.is_empty() {
            let sheet = UserStyleSheet::new(
                &cosmetic.css,
                UserContentInjectedFrames::AllFrames,
                UserStyleLevel::User,
                &[],
                &[],
            );
            ucm.add_style_sheet(&sheet);
        }
        if !cosmetic.script.is_empty() {
            let script = UserScript::new(
                &cosmetic.script,
                UserContentInjectedFrames::AllFrames,
                UserScriptInjectionTime::Start,
                &[],
                &[],
            );
            ucm.add_script(&script);
        }
    }

    // Autofill saved password for this host if available
    if let Some(host) = extract_host(url) {
        if let Some(entry) = crate::passwords::passwords_for_host(&host).into_iter().next() {
            let fill = UserScript::new(
                &crate::passwords::password_autofill_script(&entry.username, &entry.password),
                UserContentInjectedFrames::TopFrame,
                UserScriptInjectionTime::End,
                &[],
                &[],
            );
            ucm.add_script(&fill);
        }
    }

    // Inject enabled user extensions (.js / .user.js / .css)
    for ext in crate::extensions::load_extensions() {
        if let Some(payload) = crate::extensions::read_extension_payload(&ext) {
            if ext.kind == "css" {
                let sheet = UserStyleSheet::new(
                    &payload,
                    UserContentInjectedFrames::AllFrames,
                    UserStyleLevel::User,
                    &[],
                    &[],
                );
                ucm.add_style_sheet(&sheet);
            } else {
                let script = UserScript::new(
                    &payload,
                    UserContentInjectedFrames::TopFrame,
                    UserScriptInjectionTime::End,
                    &[],
                    &[],
                );
                ucm.add_script(&script);
            }
        }
    }
}

pub fn build_sleeping_placeholder<F: Fn() + 'static>(
    title: &str,
    url: &str,
    on_wake: F,
) -> gtk::Box {
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 12);
    vbox.set_halign(gtk::Align::Center);
    vbox.set_valign(gtk::Align::Center);
    vbox.set_hexpand(true);
    vbox.set_vexpand(true);

    let icon = gtk::Image::from_icon_name(
        Some("preferences-system-time-symbolic"),
        gtk::IconSize::Dialog,
    );
    icon.set_opacity(0.65);

    let heading = gtk::Label::new(Some("Tab inactive to save memory"));
    heading.set_markup("<span weight='600' size='13000'>Tab inactive to save memory</span>");

    let sub = gtk::Label::new(Some(&format!("{title}\n{url}")));
    sub.set_justify(gtk::Justification::Center);
    sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    sub.set_max_width_chars(64);
    sub.set_opacity(0.75);

    let wake_btn = gtk::Button::with_label("Wake Tab");
    wake_btn.connect_clicked(move |_| on_wake());

    vbox.pack_start(&icon, false, false, 0);
    vbox.pack_start(&heading, false, false, 0);
    vbox.pack_start(&sub, false, false, 0);
    vbox.pack_start(&wake_btn, false, false, 6);

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    outer.set_hexpand(true);
    outer.set_vexpand(true);
    outer.pack_start(&vbox, true, true, 0);
    outer.show_all();
    outer
}

pub fn handle_load_event_update(
    load_event: LoadEvent,
    webview: &WebView,
    ucm: &UserContentManager,
    state: &Arc<RwLock<SharedShieldState>>,
) -> Option<String> {
    let uri = webview.uri().map(|s| s.to_string()).unwrap_or_default();
    let page_id = webview.page_id();

    match load_event {
        LoadEvent::Started => {
            if let Ok(r) = state.read() {
                r.reset_page_stats(page_id);
                r.set_page_url(page_id, &uri);
            }
        }
        LoadEvent::Committed => {
            if let Ok(r) = state.read() {
                r.set_page_url(page_id, &uri);
            }
            apply_cosmetic_filtering(webview, ucm, &uri, state);
        }
        LoadEvent::Finished => {}
        _ => {}
    }

    if uri.is_empty() {
        None
    } else {
        Some(uri)
    }
}
