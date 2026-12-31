use crate::adblock_engine::{
    compute_config_fingerprint, download_filter_list, list_file_path, ShieldEngine,
};
use crate::config::{BrowserConfig, SearchEngine};
use crate::home::render_home_html;
use crate::ipc::SharedShieldState;
use crate::memory::{
    apply_memory_pressure_settings, configure_web_context_memory, measure_browser_memory,
    MemoryStats,
};
use crate::privacy::{extract_host, resolve_omnibox_input};
use crate::tab::{
    apply_cosmetic_filtering, build_low_memory_settings, build_sleeping_placeholder,
    create_webview_for_tab, handle_load_event_update, TabRecord,
};
use crate::ubo_resources::element_picker_script;
use gdk::keys::constants as keys;
use gtk::prelude::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use javascriptcore::ValueExt;
use webkit2gtk::{
    CookieAcceptPolicy, CookieManagerExt, CookiePersistentStorage, DownloadExt, FindControllerExt,
    FindOptions, LoadEvent, Settings, URIRequestExt, URISchemeRequestExt, UserContentManager,
    UserContentManagerExt, WebContext, WebContextExt, WebInspectorExt, WebView, WebViewExt,
};

const CHROME_CSS: &str = r#"
window, .browser-root {
    background-color: #090e0e;
    color: #e8efef;
}
headerbar.tabbar-header {
    background-color: #090e0e;
    background-image: none;
    border: none;
    box-shadow: none;
    padding: 3px 6px 2px 6px;
    min-height: 36px;
}
headerbar.tabbar-header button.titlebutton {
    background: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    color: #8ea0a0;
    min-width: 26px;
    min-height: 26px;
    margin: 2px 1px;
    padding: 0;
}
headerbar.tabbar-header button.titlebutton:hover {
    background-color: rgba(255, 255, 255, 0.08);
    color: #e8efef;
}
headerbar.tabbar-header button.titlebutton.close:hover {
    background-color: #c42b1c;
    color: #ffffff;
}
.tabbar {
    background-color: #090e0e;
}
.tabbar scrollbar, .tabbar scrollbar trough, .tabbar scrollbar slider {
    min-height: 0;
    min-width: 0;
    opacity: 0;
}
.tab-item {
    background-color: transparent;
    border: none;
    border-right: 1px solid #1e2828;
    border-radius: 8px;
    padding: 2px 6px 2px 10px;
    margin: 3px 2px;
    min-height: 28px;
}
.tab-item:hover {
    background-color: #152020;
    border-right-color: transparent;
}
.tab-item.active {
    background-color: #1d2b2b;
    border-right-color: transparent;
}
.tab-item label {
    color: #8fa1a1;
    font-size: 12px;
}
.tab-item.active label {
    color: #f0f6f6;
    font-weight: 500;
}
.tab-item.sleeping label {
    color: #5b6d6d;
}
.tab-item.private.active {
    background-color: #241e33;
}
.tab-select {
    background: transparent;
    border: none;
    box-shadow: none;
    padding: 0 4px 0 0;
}
.tab-close {
    background: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    color: #7d9090;
    padding: 2px;
    min-width: 18px;
    min-height: 18px;
}
.tab-close:hover {
    background-color: rgba(255, 255, 255, 0.14);
    color: #f0f6f6;
}
.new-tab-btn {
    background: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    color: #8fa1a1;
    min-width: 26px;
    min-height: 26px;
    padding: 0;
    margin: 3px 0 3px 4px;
}
.new-tab-btn:hover {
    background-color: rgba(255, 255, 255, 0.10);
    color: #f0f6f6;
}
.toolbar {
    background-color: #0e1515;
    border-bottom: 1px solid #192424;
    padding: 4px 10px;
}
.nav-btn {
    background: transparent;
    border: none;
    box-shadow: none;
    border-radius: 999px;
    color: #cbd8d8;
    min-width: 28px;
    min-height: 28px;
    padding: 2px;
}
.nav-btn:hover {
    background-color: rgba(255, 255, 255, 0.09);
    color: #f0f6f6;
}
.nav-btn:active {
    background-color: rgba(255, 255, 255, 0.15);
}
.nav-btn:disabled {
    color: #4b5a5a;
}
.omnibox {
    background-color: #090e0e;
    color: #e8efef;
    border: 1px solid #1f2d2d;
    border-radius: 8px;
    box-shadow: none;
    padding: 4px 12px;
    min-height: 30px;
    font-size: 13px;
    caret-color: #5bb0b0;
}
.omnibox:hover {
    border-color: #2f4a4a;
}
.omnibox:focus {
    background-color: #090e0e;
    border: 1px solid #52a3a3;
}
.omnibox image.left {
    color: #8fa1a1;
    margin-right: 6px;
}
.omnibox progress {
    background-color: #52a3a3;
    border-radius: 999px;
    min-height: 2px;
}
.shield-btn {
    background-color: #131c1c;
    color: #dce6e6;
    border: 1px solid #243636;
    box-shadow: none;
    border-radius: 8px;
    font-size: 11.5px;
    font-weight: 500;
    padding: 2px 9px;
    min-height: 26px;
}
.shield-btn:hover {
    background-color: #1f2e2e;
}
.shield-icon-on {
    color: #e8efef;
}
.shield-btn.off, .shield-btn.off label {
    color: #6a7c7c;
}
.mem-btn {
    background-color: transparent;
    color: #8fa1a1;
    border: 1px solid #243636;
    box-shadow: none;
    border-radius: 8px;
    font-size: 11.5px;
    padding: 2px 9px;
    min-height: 26px;
}
.mem-btn:hover {
    background-color: rgba(255, 255, 255, 0.08);
    color: #e8efef;
}
.bookmarks-bar {
    background-color: #0d1414;
    border-bottom: 1px solid #182222;
    padding: 2px 10px;
    min-height: 26px;
}
.bm-pill {
    background: transparent;
    border: none;
    box-shadow: none;
    border-radius: 6px;
    color: #b5c6c6;
    font-size: 11.5px;
    padding: 2px 8px;
    min-height: 22px;
}
.bm-pill:hover {
    background-color: rgba(255, 255, 255, 0.08);
    color: #f0f6f6;
}
.dl-chip {
    color: #6ec1c1;
    font-size: 11.5px;
    padding: 0 6px;
}
.findbar {
    background-color: #111818;
    border-top: 1px solid #243636;
    padding: 6px 10px;
}
popover, popover.background {
    background-color: #111818;
    color: #e8efef;
    border: 1px solid #253636;
    border-radius: 10px;
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.58);
}
menu {
    background-color: #111818;
    color: #e8efef;
    border: 1px solid #253636;
    padding: 4px;
}
menuitem {
    border-radius: 6px;
    padding: 6px 10px;
}
menuitem:hover {
    background-color: #1e2c2c;
}
"#;

pub struct BrowserApp {
    pub window: gtk::Window,
    pub tab_strip: gtk::Box,
    pub new_tab_btn: gtk::Button,
    pub stack: gtk::Stack,
    pub omnibox: gtk::Entry,
    pub back_btn: gtk::Button,
    pub forward_btn: gtk::Button,
    pub reload_icon: gtk::Image,
    pub shield_btn: gtk::Button,
    pub shield_icon: gtk::Image,
    pub shield_lbl: gtk::Label,
    pub mem_btn: gtk::Button,
    pub bookmark_icon: gtk::Image,
    pub find_bar: gtk::Box,
    pub find_entry: gtk::Entry,
    pub web_context: WebContext,
    pub ephemeral_context: WebContext,
    pub web_settings: Settings,
    pub state: Arc<RwLock<SharedShieldState>>,
    pub cached_mem: Arc<Mutex<MemoryStats>>,
    pub config_dirty: Arc<AtomicBool>,
    pub tabs: Vec<TabRecord>,
    pub active_tab_id: Option<u64>,
    pub next_tab_id: u64,
    pub updating_omnibox: bool,
}

const LOGO_SVG: &[u8] = include_bytes!("../../../assets/shieldsurf.svg");

fn load_logo_pixbuf(size: i32) -> Option<gdk::gdk_pixbuf::Pixbuf> {
    use gdk::gdk_pixbuf::prelude::*;
    let loader = gdk::gdk_pixbuf::PixbufLoader::with_type("svg").ok()?;
    loader.set_size(size, size);
    loader.write(LOGO_SVG).ok()?;
    loader.close().ok()?;
    loader.pixbuf()
}

pub fn init_web_context(
    ephemeral: bool,
    ext_dir: Option<&Path>,
    socket_path: &Path,
    state: Arc<RwLock<SharedShieldState>>,
) -> WebContext {
    let ctx = if ephemeral {
        WebContext::new_ephemeral()
    } else {
        WebContext::new()
    };

    let (low_mem, block_3p) = {
        let g = state.read().unwrap();
        (g.config.low_memory_mode, g.config.block_third_party_cookies)
    };

    configure_web_context_memory(&ctx, low_mem);

    if let Some(cm) = ctx.cookie_manager() {
        if !ephemeral {
            let cookie_path = BrowserConfig::data_dir().join("cookies.sqlite");
            if let Some(parent) = cookie_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            cm.set_persistent_storage(&cookie_path.to_string_lossy(), CookiePersistentStorage::Sqlite);
        }
        cm.set_accept_policy(if block_3p {
            CookieAcceptPolicy::NoThirdParty
        } else {
            CookieAcceptPolicy::Always
        });
    }

    if let Some(dir) = ext_dir {
        let dir_str = dir.to_string_lossy().to_string();
        let sock_str = socket_path.to_string_lossy().to_string();
        ctx.connect_initialize_web_extensions(move |c| {
            c.set_web_extensions_directory(&dir_str);
            let variant = glib::Variant::from(sock_str.as_str());
            c.set_web_extensions_initialization_user_data(&variant);
        });
    }

    let st_for_scheme = Arc::clone(&state);
    ctx.register_uri_scheme("shield", move |req| {
        let html = render_home_html(&st_for_scheme, ephemeral);
        let bytes = glib::Bytes::from_owned(html.into_bytes());
        let len = bytes.len() as i64;
        let stream = gio::MemoryInputStream::from_bytes(&bytes);
        req.finish(&stream, len, Some("text/html; charset=utf-8"));
    });

    ctx
}

fn attach_download_handler(ctx: &WebContext, download_lbl: &gtk::Label) {
    let dl_lbl = download_lbl.clone();
    ctx.connect_download_started(move |_, download| {
        let lbl_c = dl_lbl.clone();
        download.connect_decide_destination(move |dl, suggested| {
            let base_dir = std::env::var("HOME")
                .map(|h| PathBuf::from(h).join("Downloads"))
                .unwrap_or_else(|_| PathBuf::from("."));
            let _ = std::fs::create_dir_all(&base_dir);
            let safe_name = Path::new(suggested)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("download.bin");
            let mut target = base_dir.join(safe_name);
            let mut idx = 1u32;
            while target.exists() {
                target = base_dir.join(format!("{idx}-{safe_name}"));
                idx += 1;
            }
            let uri = format!("file://{}", target.to_string_lossy());
            dl.set_destination(&uri);
            lbl_c.set_text(&format!("⬇ {safe_name}"));
            lbl_c.show();
            true
        });
        let lbl_done = dl_lbl.clone();
        download.connect_finished(move |_| {
            lbl_done.set_text("⬇ Saved");
            let l_hide = lbl_done.clone();
            glib::timeout_add_local_once(Duration::from_secs(4), move || {
                l_hide.hide();
            });
        });
    });
}

pub fn launch_browser(
    initial_url: Option<String>,
    ext_dir: Option<&Path>,
    socket_path: &Path,
    state: Arc<RwLock<SharedShieldState>>,
    smoke_test_secs: Option<u64>,
) {
    if gtk::init().is_err() {
        eprintln!("Failed to initialize GTK3 display.");
        std::process::exit(1);
    }

    let provider = gtk::CssProvider::new();
    let _ = provider.load_from_data(CHROME_CSS.as_bytes());
    if let Some(screen) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let (low_mem, mem_limit, homepage) = {
        let g = state.read().unwrap();
        (
            g.config.low_memory_mode,
            g.config.memory_limit_mb,
            g.config.homepage.clone(),
        )
    };
    apply_memory_pressure_settings(mem_limit, low_mem);

    let web_context = init_web_context(false, ext_dir, socket_path, Arc::clone(&state));
    let ephemeral_context = init_web_context(true, ext_dir, socket_path, Arc::clone(&state));
    let web_settings = build_low_memory_settings(low_mem);

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("ShieldSurf");
    window.set_default_size(1240, 820);
    if let Some(icon) = load_logo_pixbuf(64) {
        window.set_icon(Some(&icon));
    }

    // Unified Chrome/Brave top tab-strip HeaderBar (Client-Side Decorations)
    let headerbar = gtk::HeaderBar::new();
    headerbar.set_show_close_button(true);
    headerbar.set_decoration_layout(Some(":minimize,maximize,close"));
    headerbar.style_context().add_class("tabbar-header");
    let empty_custom_title = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    headerbar.set_custom_title(Some(&empty_custom_title));

    if let Some(bar_icon) = load_logo_pixbuf(20) {
        let logo_img = gtk::Image::from_pixbuf(Some(&bar_icon));
        logo_img.set_margin_start(4);
        logo_img.set_margin_end(4);
        logo_img.set_margin_bottom(3);
        logo_img.set_tooltip_text(Some("ShieldSurf"));
        headerbar.pack_start(&logo_img);
    }

    let tab_bar_row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    tab_bar_row.style_context().add_class("tabbar");
    tab_bar_row.set_hexpand(true);

    let tab_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    tab_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
    tab_scroll.set_hexpand(true);
    let tab_strip = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    tab_scroll.add(&tab_strip);

    let new_tab_btn = gtk::Button::new();
    new_tab_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("list-add-symbolic"),
        gtk::IconSize::Menu,
    )));
    new_tab_btn.set_relief(gtk::ReliefStyle::None);
    new_tab_btn.style_context().add_class("new-tab-btn");
    new_tab_btn.set_tooltip_text(Some("New Tab (Ctrl+T)"));
    tab_strip.pack_start(&new_tab_btn, false, false, 0);

    tab_bar_row.pack_start(&tab_scroll, true, true, 0);
    headerbar.pack_start(&tab_bar_row);
    window.set_titlebar(Some(&headerbar));

    let download_lbl = gtk::Label::new(None);
    download_lbl.style_context().add_class("dl-chip");
    download_lbl.set_no_show_all(true);

    attach_download_handler(&web_context, &download_lbl);
    attach_download_handler(&ephemeral_context, &download_lbl);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.style_context().add_class("browser-root");

    // Chrome/Brave Navigation Toolbar
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    toolbar.style_context().add_class("toolbar");

    let back_btn = gtk::Button::new();
    back_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("go-previous-symbolic"),
        gtk::IconSize::Menu,
    )));
    back_btn.set_relief(gtk::ReliefStyle::None);
    back_btn.style_context().add_class("nav-btn");
    back_btn.set_tooltip_text(Some("Back"));

    let forward_btn = gtk::Button::new();
    forward_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("go-next-symbolic"),
        gtk::IconSize::Menu,
    )));
    forward_btn.set_relief(gtk::ReliefStyle::None);
    forward_btn.style_context().add_class("nav-btn");
    forward_btn.set_tooltip_text(Some("Forward"));

    let reload_icon = gtk::Image::from_icon_name(Some("view-refresh-symbolic"), gtk::IconSize::Menu);
    let reload_btn = gtk::Button::new();
    reload_btn.set_image(Some(&reload_icon));
    reload_btn.set_relief(gtk::ReliefStyle::None);
    reload_btn.style_context().add_class("nav-btn");
    reload_btn.set_tooltip_text(Some("Reload (Ctrl+R)"));

    let home_btn = gtk::Button::new();
    home_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("go-home-symbolic"),
        gtk::IconSize::Menu,
    )));
    home_btn.set_relief(gtk::ReliefStyle::None);
    home_btn.style_context().add_class("nav-btn");
    home_btn.set_tooltip_text(Some("Home"));

    let omnibox = gtk::Entry::new();
    omnibox.style_context().add_class("omnibox");
    omnibox.set_hexpand(true);
    omnibox.set_placeholder_text(Some("Search or type a URL"));
    omnibox.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("system-search-symbolic"));
    omnibox.set_icon_activatable(gtk::EntryIconPosition::Primary, false);

    let bookmark_icon =
        gtk::Image::from_icon_name(Some("non-starred-symbolic"), gtk::IconSize::Menu);
    let bookmark_btn = gtk::Button::new();
    bookmark_btn.set_image(Some(&bookmark_icon));
    bookmark_btn.set_relief(gtk::ReliefStyle::None);
    bookmark_btn.style_context().add_class("nav-btn");
    bookmark_btn.set_tooltip_text(Some("Bookmark this page"));

    let shield_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let shield_icon =
        gtk::Image::from_icon_name(Some("security-high-symbolic"), gtk::IconSize::Menu);
    shield_icon.style_context().add_class("shield-icon-on");
    let shield_lbl = gtk::Label::new(Some("0"));
    shield_box.pack_start(&shield_icon, false, false, 0);
    shield_box.pack_start(&shield_lbl, false, false, 0);
    let shield_btn = gtk::Button::new();
    shield_btn.add(&shield_box);
    shield_btn.set_relief(gtk::ReliefStyle::None);
    shield_btn.style_context().add_class("shield-btn");
    shield_btn.set_tooltip_text(Some("Shields & uBlock Origin Engine"));

    let mem_btn = gtk::Button::with_label("-- MB");
    mem_btn.set_relief(gtk::ReliefStyle::None);
    mem_btn.style_context().add_class("mem-btn");
    mem_btn.set_tooltip_text(Some("Memory Saver & Physical RAM"));

    let ext_btn = gtk::Button::new();
    ext_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("application-x-addon-symbolic"),
        gtk::IconSize::Menu,
    )));
    ext_btn.set_relief(gtk::ReliefStyle::None);
    ext_btn.style_context().add_class("nav-btn");
    ext_btn.set_tooltip_text(Some("Extensions (.user.js / .css)"));

    let pw_btn = gtk::Button::new();
    pw_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("dialog-password-symbolic"),
        gtk::IconSize::Menu,
    )));
    pw_btn.set_relief(gtk::ReliefStyle::None);
    pw_btn.style_context().add_class("nav-btn");
    pw_btn.set_tooltip_text(Some("Password Manager"));

    let search_engine_btn = gtk::Button::new();
    search_engine_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("system-search-symbolic"),
        gtk::IconSize::Menu,
    )));
    search_engine_btn.set_relief(gtk::ReliefStyle::None);
    search_engine_btn.style_context().add_class("nav-btn");
    search_engine_btn.set_tooltip_text(Some("Search Engine (Normal / Private Tabs)"));

    let new_priv_btn = gtk::Button::new();
    new_priv_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("changes-prevent-symbolic"),
        gtk::IconSize::Menu,
    )));
    new_priv_btn.set_relief(gtk::ReliefStyle::None);
    new_priv_btn.style_context().add_class("nav-btn");
    new_priv_btn.set_tooltip_text(Some("New Private Tab (Ctrl+Shift+N)"));

    let menu_btn = gtk::Button::new();
    menu_btn.set_image(Some(&gtk::Image::from_icon_name(
        Some("open-menu-symbolic"),
        gtk::IconSize::Menu,
    )));
    menu_btn.set_relief(gtk::ReliefStyle::None);
    menu_btn.style_context().add_class("nav-btn");
    menu_btn.set_tooltip_text(Some("Menu & Filter Lists"));

    toolbar.pack_start(&back_btn, false, false, 0);
    toolbar.pack_start(&forward_btn, false, false, 0);
    toolbar.pack_start(&reload_btn, false, false, 0);
    toolbar.pack_start(&home_btn, false, false, 0);
    toolbar.pack_start(&omnibox, true, true, 4);
    toolbar.pack_start(&bookmark_btn, false, false, 0);
    toolbar.pack_start(&shield_btn, false, false, 1);
    toolbar.pack_start(&search_engine_btn, false, false, 0);
    toolbar.pack_start(&mem_btn, false, false, 1);
    toolbar.pack_start(&ext_btn, false, false, 0);
    toolbar.pack_start(&pw_btn, false, false, 0);
    toolbar.pack_start(&download_lbl, false, false, 0);
    toolbar.pack_start(&new_priv_btn, false, false, 0);
    toolbar.pack_start(&menu_btn, false, false, 0);

    // Content stack
    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    // Find bar
    let find_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    find_bar.style_context().add_class("findbar");
    let find_label = gtk::Label::new(Some("Find:"));
    let find_entry = gtk::Entry::new();
    find_entry.set_width_chars(28);
    let find_prev = gtk::Button::with_label("Prev");
    let find_next = gtk::Button::with_label("Next");
    let find_close = gtk::Button::new();
    find_close.set_image(Some(&gtk::Image::from_icon_name(
        Some("window-close-symbolic"),
        gtk::IconSize::Menu,
    )));
    find_close.set_relief(gtk::ReliefStyle::None);
    find_bar.pack_start(&find_label, false, false, 2);
    find_bar.pack_start(&find_entry, false, false, 0);
    find_bar.pack_start(&find_prev, false, false, 0);
    find_bar.pack_start(&find_next, false, false, 0);
    find_bar.pack_end(&find_close, false, false, 0);

    // Brave-style compact bookmarks bar
    let bookmarks_bar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    bookmarks_bar.style_context().add_class("bookmarks-bar");

    root.pack_start(&toolbar, false, false, 0);
    root.pack_start(&bookmarks_bar, false, false, 0);
    root.pack_start(&stack, true, true, 0);
    root.pack_start(&find_bar, false, false, 0);

    window.add(&root);

    let cached_mem = Arc::new(Mutex::new(MemoryStats::default()));
    let config_dirty = Arc::new(AtomicBool::new(false));

    let app = Rc::new(RefCell::new(BrowserApp {
        window: window.clone(),
        tab_strip,
        new_tab_btn: new_tab_btn.clone(),
        stack,
        omnibox: omnibox.clone(),
        back_btn: back_btn.clone(),
        forward_btn: forward_btn.clone(),
        reload_icon,
        shield_btn: shield_btn.clone(),
        shield_icon,
        shield_lbl,
        mem_btn: mem_btn.clone(),
        bookmark_icon,
        find_bar: find_bar.clone(),
        find_entry: find_entry.clone(),
        web_context,
        ephemeral_context,
        web_settings,
        state,
        cached_mem: Arc::clone(&cached_mem),
        config_dirty: Arc::clone(&config_dirty),
        tabs: Vec::new(),
        active_tab_id: None,
        next_tab_id: 1,
        updating_omnibox: false,
    }));

    // Wire toolbar actions
    {
        let a = Rc::clone(&app);
        new_tab_btn.connect_clicked(move |_| open_tab(&a, "shield://home", false, true));
    }
    {
        let a = Rc::clone(&app);
        ext_btn.connect_clicked(move |btn| show_extensions_popover(&a, btn));
    }
    {
        let a = Rc::clone(&app);
        pw_btn.connect_clicked(move |_| show_passwords_dialog(&a));
    }
    // Populate Brave-style bookmarks bar
    {
        let bm_snapshot = app.borrow().state.read().unwrap().config.bookmarks.clone();
        for bm in bm_snapshot.iter().take(8) {
            let b_btn = gtk::Button::with_label(&bm.title);
            b_btn.set_relief(gtk::ReliefStyle::None);
            b_btn.style_context().add_class("bm-pill");
            b_btn.set_tooltip_text(Some(&bm.url));
            let a = Rc::clone(&app);
            let u = bm.url.clone();
            b_btn.connect_clicked(move |_| navigate_active(&a, &u));
            bookmarks_bar.pack_start(&b_btn, false, false, 0);
        }
    }
    {
        let a = Rc::clone(&app);
        new_priv_btn.connect_clicked(move |_| open_tab(&a, "shield://home", true, true));
    }
    {
        let a = Rc::clone(&app);
        back_btn.connect_clicked(move |_| {
            if let Some(wv) = active_webview(&a) {
                wv.go_back();
            }
        });
    }
    {
        let a = Rc::clone(&app);
        forward_btn.connect_clicked(move |_| {
            if let Some(wv) = active_webview(&a) {
                wv.go_forward();
            }
        });
    }
    {
        let a = Rc::clone(&app);
        reload_btn.connect_clicked(move |_| {
            let is_loading = {
                let g = a.borrow();
                g.active_tab().map(|t| t.is_loading).unwrap_or(false)
            };
            if let Some(wv) = active_webview(&a) {
                if is_loading {
                    wv.stop_loading();
                } else {
                    wv.reload();
                }
            }
        });
    }
    {
        let a = Rc::clone(&app);
        home_btn.connect_clicked(move |_| {
            let home = a.borrow().state.read().unwrap().config.homepage.clone();
            navigate_active(&a, &home);
        });
    }
    {
        let a = Rc::clone(&app);
        omnibox.connect_activate(move |entry| {
            let text = entry.text().to_string();
            let engine = {
                let b = a.borrow();
                let is_private = b.active_tab().map(|t| t.is_private).unwrap_or(false);
                b.state.read().unwrap().config.search_engine_for(is_private)
            };
            let resolved = resolve_omnibox_input(&text, engine);
            navigate_active(&a, &resolved);
        });
    }
    {
        let a = Rc::clone(&app);
        bookmark_btn.connect_clicked(move |_| toggle_bookmark_active(&a));
    }
    {
        let a = Rc::clone(&app);
        shield_btn.connect_clicked(move |btn| show_shields_popover(&a, btn));
    }
    {
        let a = Rc::clone(&app);
        search_engine_btn.connect_clicked(move |btn| show_search_engine_popover(&a, btn));
    }
    {
        let a = Rc::clone(&app);
        mem_btn.connect_clicked(move |btn| show_memory_popover(&a, btn));
    }
    {
        let a = Rc::clone(&app);
        menu_btn.connect_clicked(move |btn| show_main_menu_popover(&a, btn));
    }

    // Find bar wiring
    {
        let a = Rc::clone(&app);
        find_entry.connect_changed(move |entry| {
            let q = entry.text().to_string();
            if let Some(wv) = active_webview(&a) {
                if let Some(fc) = wv.find_controller() {
                    if q.is_empty() {
                        fc.search_finish();
                    } else {
                        fc.search(&q, FindOptions::CASE_INSENSITIVE.bits(), 100);
                    }
                }
            }
        });
    }
    {
        let a = Rc::clone(&app);
        find_next.connect_clicked(move |_| {
            if let Some(wv) = active_webview(&a) {
                if let Some(fc) = wv.find_controller() {
                    fc.search_next();
                }
            }
        });
    }
    {
        let a = Rc::clone(&app);
        find_prev.connect_clicked(move |_| {
            if let Some(wv) = active_webview(&a) {
                if let Some(fc) = wv.find_controller() {
                    fc.search_previous();
                }
            }
        });
    }
    {
        let a = Rc::clone(&app);
        find_close.connect_clicked(move |_| {
            a.borrow().find_bar.hide();
            if let Some(wv) = active_webview(&a) {
                if let Some(fc) = wv.find_controller() {
                    fc.search_finish();
                }
            }
        });
    }

    // Keyboard shortcuts
    {
        let a = Rc::clone(&app);
        window.connect_key_press_event(move |_, ev| {
            let ctrl = ev.state().contains(gdk::ModifierType::CONTROL_MASK);
            let shift = ev.state().contains(gdk::ModifierType::SHIFT_MASK);
            let kv = ev.keyval();

            if ctrl && !shift && (kv == keys::t || kv == keys::T) {
                open_tab(&a, "shield://home", false, true);
                return glib::Propagation::Stop;
            }
            if ctrl && shift && (kv == keys::n || kv == keys::N) {
                open_tab(&a, "shield://home", true, true);
                return glib::Propagation::Stop;
            }
            if ctrl && (kv == keys::w || kv == keys::W) {
                let id = a.borrow().active_tab_id;
                if let Some(tid) = id {
                    close_tab(&a, tid);
                }
                return glib::Propagation::Stop;
            }
            if ctrl && (kv == keys::l || kv == keys::L) {
                let omni = a.borrow().omnibox.clone();
                omni.grab_focus();
                omni.select_region(0, -1);
                return glib::Propagation::Stop;
            }
            if (ctrl && (kv == keys::r || kv == keys::R)) || kv == keys::F5 {
                if let Some(wv) = active_webview(&a) {
                    wv.reload();
                }
                return glib::Propagation::Stop;
            }
            if ctrl && (kv == keys::f || kv == keys::F) {
                let b = a.borrow();
                b.find_bar.show_all();
                b.find_entry.grab_focus();
                return glib::Propagation::Stop;
            }
            if kv == keys::Escape {
                let b = a.borrow();
                if b.find_bar.is_visible() {
                    b.find_bar.hide();
                    return glib::Propagation::Stop;
                }
            }
            if ctrl && (kv == keys::plus || kv == keys::equal || kv == keys::KP_Add) {
                if let Some(wv) = active_webview(&a) {
                    wv.set_zoom_level((wv.zoom_level() + 0.1).min(3.0));
                }
                return glib::Propagation::Stop;
            }
            if ctrl && (kv == keys::minus || kv == keys::KP_Subtract) {
                if let Some(wv) = active_webview(&a) {
                    wv.set_zoom_level((wv.zoom_level() - 0.1).max(0.4));
                }
                return glib::Propagation::Stop;
            }
            if ctrl && kv == keys::_0 {
                if let Some(wv) = active_webview(&a) {
                    wv.set_zoom_level(1.0);
                }
                return glib::Propagation::Stop;
            }
            if kv == keys::F12 {
                if let Some(wv) = active_webview(&a) {
                    if let Some(insp) = wv.inspector() {
                        insp.show();
                    }
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }

    {
        let st_close = Arc::clone(&app.borrow().state);
        let dirty_close = Arc::clone(&config_dirty);
        window.connect_delete_event(move |_, _| {
            if dirty_close.swap(false, Ordering::Relaxed) {
                if let Ok(g) = st_close.read() {
                    let _ = g.config.save();
                }
            }
            gtk::main_quit();
            glib::Propagation::Proceed
        });
    }

    // Background memory & config-flush thread (keeps /proc and disk I/O off the GTK UI thread)
    if smoke_test_secs.is_none() {
        let mem_bg = Arc::clone(&cached_mem);
        let st_bg = Arc::clone(&app.borrow().state);
        let dirty_bg = Arc::clone(&config_dirty);
        std::thread::Builder::new()
            .name("mem-monitor".to_string())
            .spawn(move || loop {
                let m = measure_browser_memory();
                if let Ok(mut g) = mem_bg.lock() {
                    *g = m;
                }
                if dirty_bg.swap(false, Ordering::Relaxed) {
                    if let Ok(g) = st_bg.read() {
                        let _ = g.config.save();
                    }
                }
                std::thread::sleep(Duration::from_secs(4));
            })
            .ok();
    }

    // Periodic status label & auto-hibernation check (every 3 seconds, zero I/O)
    {
        let a = Rc::clone(&app);
        glib::timeout_add_local(Duration::from_secs(3), move || {
            refresh_status_and_auto_sleep(&a);
            glib::ControlFlow::Continue
        });
    }

    window.show_all();
    find_bar.hide();

    let start_target = initial_url.unwrap_or(homepage);
    open_tab(&app, &start_target, false, true);
    refresh_status_and_auto_sleep(&app);

    if let Some(secs) = smoke_test_secs {
        let a_smoke = Rc::clone(&app);
        glib::timeout_add_local_once(Duration::from_secs(secs), move || {
            let mem = measure_browser_memory();
            let (blocked, rules) = {
                let st = a_smoke.borrow().state.clone();
                let g = st.read().unwrap();
                (
                    g.total_blocked.load(Ordering::Relaxed),
                    g.engine.active_rules_count,
                )
            };
            println!(
                "SMOKE_RESULT total_mb={:.1} main_mb={:.1} webkit_mb={:.1} webkit_procs={} blocked={} rules={}",
                mem.total_mb(),
                mem.main_mb(),
                mem.webkit_mb(),
                mem.webkit_proc_count,
                blocked,
                rules
            );
            gtk::main_quit();
        });
    } else {
        let st_sync = app.borrow().state.clone();
        glib::timeout_add_local_once(Duration::from_secs(2), move || {
            std::thread::Builder::new()
                .name("ubo-list-sync".to_string())
                .spawn(move || {
                    let missing: Vec<_> = {
                        let g = st_sync.read().unwrap();
                        g.config
                            .filter_lists
                            .iter()
                            .filter(|l| l.enabled && !list_file_path(&l.id).exists())
                            .cloned()
                            .collect()
                    };
                    if missing.is_empty() {
                        return;
                    }
                    let mut updated = Vec::new();
                    for fl in &missing {
                        if let Ok(cnt) = download_filter_list(fl) {
                            updated.push((fl.id.clone(), cnt));
                        }
                    }
                    if !updated.is_empty() {
                        if let Ok(mut w) = st_sync.write() {
                            for (id, cnt) in &updated {
                                if let Some(item) =
                                    w.config.filter_lists.iter_mut().find(|x| &x.id == id)
                                {
                                    item.rule_count = *cnt;
                                    item.last_updated = Some("synced".to_string());
                                }
                            }
                            let _ = w.config.save();
                            let cfg_clone = w.config.clone();
                            let fp = compute_config_fingerprint(&cfg_clone);
                            let new_engine = ShieldEngine::build_fresh(&cfg_clone, fp);
                            let serialized = new_engine.engine.serialize();
                            let _ = std::fs::write(BrowserConfig::engine_cache_path(), serialized);
                            let _ = std::fs::write(
                                BrowserConfig::data_dir().join("engine.meta"),
                                fp.to_string(),
                            );
                            w.set_engine(new_engine);
                        }
                    }
                })
                .ok();
        });
    }

    gtk::main();
}

impl BrowserApp {
    fn active_tab(&self) -> Option<&TabRecord> {
        let id = self.active_tab_id?;
        self.tabs.iter().find(|t| t.id == id)
    }
}

fn active_webview(app: &Rc<RefCell<BrowserApp>>) -> Option<WebView> {
    app.borrow()
        .active_tab()
        .and_then(|t| t.web_view.clone())
}

fn navigate_active(app: &Rc<RefCell<BrowserApp>>, url: &str) {
    let active_id = app.borrow().active_tab_id;
    let Some(tid) = active_id else {
        open_tab(app, url, false, true);
        return;
    };
    let is_sleeping = app
        .borrow()
        .tabs
        .iter()
        .find(|t| t.id == tid)
        .map(|t| t.is_sleeping)
        .unwrap_or(false);
    if is_sleeping {
        wake_tab(app, tid);
    }
    if let Some(wv) = active_webview(app) {
        wv.load_uri(url);
    }
}

fn open_tab(app: &Rc<RefCell<BrowserApp>>, url: &str, is_private: bool, focus: bool) {
    let (tab_id, container, tab_widget, tab_label, webview, ucm, page_id) = {
        let mut b = app.borrow_mut();
        let tab_id = b.next_tab_id;
        b.next_tab_id += 1;

        let ctx = if is_private {
            &b.ephemeral_context
        } else {
            &b.web_context
        };
        let (webview, ucm) = create_webview_for_tab(ctx, &b.web_settings, is_private);
        let page_id = webview.page_id();

        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        container.pack_start(&webview, true, true, 0);
        container.show_all();

        let stack_name = format!("tab-{tab_id}");
        b.stack.add_named(&container, &stack_name);

        // Build tab widget
        let tab_widget = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        tab_widget.style_context().add_class("tab-item");
        if is_private {
            tab_widget.style_context().add_class("private");
        }

        let select_btn = gtk::Button::new();
        select_btn.set_relief(gtk::ReliefStyle::None);
        select_btn.style_context().add_class("tab-select");
        let label_text = if is_private { "Private" } else { "New Tab" };
        let tab_label = gtk::Label::new(Some(label_text));
        tab_label.set_halign(gtk::Align::Start);
        tab_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        tab_label.set_max_width_chars(20);
        tab_label.set_width_chars(11);
        select_btn.add(&tab_label);

        let close_btn = gtk::Button::new();
        close_btn.set_image(Some(&gtk::Image::from_icon_name(
            Some("window-close-symbolic"),
            gtk::IconSize::Menu,
        )));
        close_btn.set_relief(gtk::ReliefStyle::None);
        close_btn.style_context().add_class("tab-close");

        tab_widget.pack_start(&select_btn, true, true, 0);
        tab_widget.pack_start(&close_btn, false, false, 0);
        tab_widget.show_all();

        b.tab_strip.pack_start(&tab_widget, false, false, 0);
        b.tab_strip.reorder_child(&b.new_tab_btn, -1);

        // Wire tab select & close & middle click / context menu
        {
            let a = Rc::clone(app);
            select_btn.connect_clicked(move |_| switch_to_tab(&a, tab_id));
        }
        {
            let a = Rc::clone(app);
            select_btn.connect_button_press_event(move |btn, ev| {
                if ev.button() == 2 {
                    close_tab(&a, tab_id);
                    return glib::Propagation::Stop;
                }
                if ev.button() == 3 {
                    show_tab_context_menu(&a, tab_id, btn);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let a = Rc::clone(app);
            close_btn.connect_clicked(move |_| close_tab(&a, tab_id));
        }

        let record = TabRecord {
            id: tab_id,
            title: label_text.to_string(),
            url: url.to_string(),
            is_loading: false,
            is_private,
            is_sleeping: false,
            progress: 0.0,
            last_active: Instant::now(),
            page_id,
            web_view: Some(webview.clone()),
            user_content: Some(ucm.clone()),
            session_state: None,
            container: container.clone(),
            tab_button_label: tab_label.clone(),
            tab_widget: tab_widget.clone(),
        };
        b.tabs.push(record);

        (tab_id, container, tab_widget, tab_label, webview, ucm, page_id)
    };

    let _ = (&container, &tab_widget, &tab_label);
    connect_webview_signals(app, tab_id, &webview, &ucm);

    if let Ok(r) = app.borrow().state.read() {
        r.set_page_url(page_id, url);
    }
    webview.load_uri(url);

    if focus {
        switch_to_tab(app, tab_id);
    }
}

fn connect_webview_signals(
    app: &Rc<RefCell<BrowserApp>>,
    tab_id: u64,
    webview: &WebView,
    ucm: &UserContentManager,
) {
    // Load changed
    {
        let a = Rc::clone(app);
        let ucm_c = ucm.clone();
        webview.connect_load_changed(move |wv, ev| {
            let state = a.borrow().state.clone();
            let updated_uri = handle_load_event_update(ev, wv, &ucm_c, &state);
            let is_loading = !matches!(ev, LoadEvent::Finished);
            let title = wv.title().map(|s| s.to_string()).unwrap_or_default();

            if let Ok(mut b) = a.try_borrow_mut() {
                let is_private = b
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .map(|t| t.is_private)
                    .unwrap_or(false);
                if let Some(tab) = b.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.is_loading = is_loading;
                    if let Some(u) = &updated_uri {
                        tab.url = u.clone();
                    }
                    if !title.is_empty() {
                        tab.title = title.clone();
                        tab.tab_button_label.set_text(&title);
                    }
                }
                if matches!(ev, LoadEvent::Finished) && !is_private {
                    if let Some(u) = &updated_uri {
                        if let Ok(mut w) = b.state.write() {
                            w.config.record_history(&title, u);
                        }
                        b.config_dirty.store(true, Ordering::Relaxed);
                    }
                }
            }
            sync_chrome_to_active_tab(&a);
        });
    }

    // URI changed
    {
        let a = Rc::clone(app);
        webview.connect_uri_notify(move |wv| {
            let uri = wv.uri().map(|s| s.to_string()).unwrap_or_default();
            if let Ok(mut b) = a.try_borrow_mut() {
                if let Some(tab) = b.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.url = uri.clone();
                }
            }
            sync_chrome_to_active_tab(&a);
        });
    }

    // Title changed
    {
        let a = Rc::clone(app);
        webview.connect_title_notify(move |wv| {
            let title = wv.title().map(|s| s.to_string()).unwrap_or_default();
            if title.is_empty() {
                return;
            }
            if let Ok(mut b) = a.try_borrow_mut() {
                if let Some(tab) = b.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.title = title.clone();
                    tab.tab_button_label.set_text(&title);
                }
            }
            sync_chrome_to_active_tab(&a);
        });
    }

    // Estimated load progress
    {
        let a = Rc::clone(app);
        webview.connect_estimated_load_progress_notify(move |wv| {
            let p = wv.estimated_load_progress();
            if let Ok(mut b) = a.try_borrow_mut() {
                if let Some(tab) = b.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.progress = if p >= 0.999 { 0.0 } else { p };
                }
            }
            sync_chrome_to_active_tab(&a);
        });
    }

    // uBO Element Picker message handler
    {
        let a = Rc::clone(app);
        let wv_c = webview.clone();
        let ucm_c = ucm.clone();
        ucm.connect_script_message_received(Some("uboPicker"), move |_, res| {
            let rule = res
                .js_value()
                .map(|v| v.to_str().to_string())
                .unwrap_or_default();
            if rule.trim().is_empty() {
                return;
            }
            let state = a.borrow().state.clone();
            if let Ok(mut w) = state.write() {
                if !w.config.custom_rules.contains(&rule) {
                    w.config.custom_rules.push(rule);
                    let _ = w.config.save();
                    let cfg_clone = w.config.clone();
                    let fp = compute_config_fingerprint(&cfg_clone);
                    let new_eng = ShieldEngine::build_fresh(&cfg_clone, fp);
                    w.set_engine(new_eng);
                }
            };
            let uri = wv_c.uri().map(|s| s.to_string()).unwrap_or_default();
            apply_cosmetic_filtering(&wv_c, &ucm_c, &uri, &state);
        });
    }

    // Password capture message handler (disabled in private tabs)
    if !is_private {
        let a = Rc::clone(app);
        ucm.connect_script_message_received(Some("shieldPassword"), move |_, res| {
            let raw = res
                .js_value()
                .map(|v| v.to_str().to_string())
                .unwrap_or_default();
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return;
            };
            let host = v.get("host").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let user = v.get("username").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let pass = v.get("password").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if host.is_empty() || pass.is_empty() {
                return;
            }
            let parent = a.borrow().window.clone();
            let dlg = gtk::MessageDialog::new(
                Some(&parent),
                gtk::DialogFlags::MODAL,
                gtk::MessageType::Question,
                gtk::ButtonsType::None,
                &format!("Save password for {host}?"),
            );
            dlg.set_secondary_text(Some(&format!("Username: {}", if user.is_empty() { "(none)" } else { &user })));
            dlg.add_button("Not now", gtk::ResponseType::Cancel);
            dlg.add_button("Save", gtk::ResponseType::Accept);
            if dlg.run() == gtk::ResponseType::Accept {
                crate::passwords::upsert_password(&host, &user, &pass);
            }
            dlg.close();
        });
    }

    // Recover cleanly if a WebKitWebProcess crashes or hits OOM
    {
        webview.connect_web_process_terminated(move |wv, reason| {
            eprintln!("WebProcess terminated ({reason:?}); auto-reloading tab.");
            let wv_r = wv.clone();
            glib::timeout_add_local_once(Duration::from_millis(400), move || {
                wv_r.reload();
            });
        });
    }

    // Open target="_blank" / new window links in a new tab
    {
        let a = Rc::clone(app);
        webview.connect_create(move |wv, nav_action| {
            if let Some(req) = nav_action.request() {
                if let Some(uri) = req.uri() {
                    let is_priv = wv.is_ephemeral();
                    let uri_str = uri.to_string();
                    let a_c = Rc::clone(&a);
                    glib::idle_add_local_once(move || {
                        open_tab(&a_c, &uri_str, is_priv, true);
                    });
                }
            }
            None
        });
    }
}

fn switch_to_tab(app: &Rc<RefCell<BrowserApp>>, tab_id: u64) {
    let needs_wake = {
        let mut b = app.borrow_mut();
        b.active_tab_id = Some(tab_id);
        let mut wake = false;
        for tab in &mut b.tabs {
            let sc = tab.tab_widget.style_context();
            if tab.id == tab_id {
                sc.add_class("active");
                tab.last_active = Instant::now();
                wake = tab.is_sleeping;
            } else {
                sc.remove_class("active");
            }
        }
        b.stack.set_visible_child_name(&format!("tab-{tab_id}"));
        wake
    };

    if needs_wake {
        wake_tab(app, tab_id);
    }
    sync_chrome_to_active_tab(app);
}

fn sleep_tab(app: &Rc<RefCell<BrowserApp>>, tab_id: u64) {
    let (wv_opt, all_others_sleeping) = {
        let mut b = app.borrow_mut();
        let active_id = b.active_tab_id;
        // Don't sleep the currently visible tab unless explicitly requested? Allow manual sleep,
        // just switch/show placeholder cleanly.
        let others_active = b
            .tabs
            .iter()
            .any(|t| t.id != tab_id && !t.is_sleeping);

        let Some(tab) = b.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        if tab.is_sleeping {
            return;
        }
        let wv = tab.web_view.take();
        tab.user_content = None;
        if let Some(ref view) = wv {
            tab.session_state = view.session_state();
            tab.container.remove(view);
        }
        tab.is_sleeping = true;
        tab.is_loading = false;
        tab.progress = 0.0;
        tab.tab_widget.style_context().add_class("sleeping");
        tab.tab_button_label.set_text(&tab.title);

        let title_c = tab.title.clone();
        let url_c = tab.url.clone();
        let a_wake = Rc::clone(app);
        let placeholder = build_sleeping_placeholder(&title_c, &url_c, move || {
            wake_tab(&a_wake, tab_id);
        });
        tab.container.pack_start(&placeholder, true, true, 0);
        let _ = active_id;
        (wv, !others_active)
    };

    if let Some(wv) = wv_opt {
        let _ = all_others_sleeping;
        wv.terminate_web_process();
        drop(wv);
    }
    refresh_status_and_auto_sleep(app);
}

fn wake_tab(app: &Rc<RefCell<BrowserApp>>, tab_id: u64) {
    let wake_info = {
        let mut b = app.borrow_mut();
        let Some(idx) = b.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        if !b.tabs[idx].is_sleeping {
            return;
        }
        let is_priv = b.tabs[idx].is_private;
        let ctx = if is_priv {
            b.ephemeral_context.clone()
        } else {
            b.web_context.clone()
        };
        let settings = b.web_settings.clone();
        let (wv, ucm) = create_webview_for_tab(&ctx, &settings, is_priv);
        let page_id = wv.page_id();

        let tab = &mut b.tabs[idx];
        for child in tab.container.children() {
            tab.container.remove(&child);
        }
        tab.container.pack_start(&wv, true, true, 0);
        tab.container.show_all();
        tab.is_sleeping = false;
        tab.last_active = Instant::now();
        tab.page_id = page_id;
        tab.web_view = Some(wv.clone());
        tab.user_content = Some(ucm.clone());
        tab.tab_widget.style_context().remove_class("sleeping");
        tab.tab_button_label.set_text(&tab.title);

        let url = tab.url.clone();
        let session = tab.session_state.take();
        (wv, ucm, url, session, page_id)
    };

    let (wv, ucm, url, session, page_id) = wake_info;
    connect_webview_signals(app, tab_id, &wv, &ucm);
    if let Ok(r) = app.borrow().state.read() {
        r.set_page_url(page_id, &url);
    }
    if let Some(st) = session {
        wv.restore_session_state(&st);
        // Ensure active load
        if wv.uri().is_none() {
            wv.load_uri(&url);
        }
    } else {
        wv.load_uri(&url);
    }
    sync_chrome_to_active_tab(app);
}

fn close_tab(app: &Rc<RefCell<BrowserApp>>, tab_id: u64) {
    let (removed, tab_strip, stack, next_to_focus) = {
        let mut b = app.borrow_mut();
        let Some(idx) = b.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        let removed = b.tabs.remove(idx);
        let next_id = if b.active_tab_id == Some(tab_id) {
            b.active_tab_id = None;
            if !b.tabs.is_empty() {
                let next_idx = idx.min(b.tabs.len() - 1);
                Some(b.tabs[next_idx].id)
            } else {
                None
            }
        } else {
            None
        };
        (removed, b.tab_strip.clone(), b.stack.clone(), next_id)
    };

    // Perform GTK widget removal & WebProcess teardown OUTSIDE RefCell borrow
    tab_strip.remove(&removed.tab_widget);
    stack.remove(&removed.container);
    if let Some(ref wv) = removed.web_view {
        wv.terminate_web_process();
    }
    drop(removed);

    if let Some(next_id) = next_to_focus {
        switch_to_tab(app, next_id);
    } else if app.borrow().tabs.is_empty() {
        open_tab(app, "shield://home", false, true);
    }
}

fn sync_chrome_to_active_tab(app: &Rc<RefCell<BrowserApp>>) {
    let Ok(mut b) = app.try_borrow_mut() else {
        return;
    };
    let Some(tab) = b.active_tab() else {
        return;
    };

    let url = tab.url.clone();
    let title = tab.title.clone();
    let is_loading = tab.is_loading;
    let progress = tab.progress;
    let page_id = tab.page_id;
    let (can_back, can_fwd) = tab
        .web_view
        .as_ref()
        .map(|wv| (wv.can_go_back(), wv.can_go_forward()))
        .unwrap_or((false, false));

    b.window.set_title(&format!("{title} — ShieldSurf"));
    b.back_btn.set_sensitive(can_back);
    b.forward_btn.set_sensitive(can_fwd);
    b.reload_icon.set_from_icon_name(
        Some(if is_loading {
            "process-stop-symbolic"
        } else {
            "view-refresh-symbolic"
        }),
        gtk::IconSize::Menu,
    );

    if !b.omnibox.has_focus() && !b.updating_omnibox {
        b.updating_omnibox = true;
        let display_url = if url.starts_with("shield://") || url == "about:blank" {
            ""
        } else {
            url.as_str()
        };
        b.omnibox.set_text(display_url);
        b.updating_omnibox = false;
    }
    let omni_icon = if url.starts_with("https://") {
        "channel-secure-symbolic"
    } else if url.starts_with("http://") {
        "channel-insecure-symbolic"
    } else {
        "system-search-symbolic"
    };
    b.omnibox
        .set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some(omni_icon));
    b.omnibox.set_progress_fraction(progress);

    let (blocked_count, shields_on, is_bookmarked) = {
        let g = b.state.read().unwrap();
        let host = extract_host(&url);
        let on = g.config.is_shields_enabled_for(host.as_deref());
        let cnt = g.blocked_count_for_page(page_id);
        let bm = g.config.bookmarks.iter().any(|bm| bm.url == url);
        (cnt, on, bm)
    };

    b.shield_lbl.set_text(&blocked_count.to_string());
    let sc = b.shield_btn.style_context();
    let ic_sc = b.shield_icon.style_context();
    if shields_on {
        sc.remove_class("off");
        ic_sc.add_class("shield-icon-on");
    } else {
        sc.add_class("off");
        ic_sc.remove_class("shield-icon-on");
    }
    b.bookmark_icon.set_from_icon_name(
        Some(if is_bookmarked {
            "starred-symbolic"
        } else {
            "non-starred-symbolic"
        }),
        gtk::IconSize::Menu,
    );
}

fn refresh_status_and_auto_sleep(app: &Rc<RefCell<BrowserApp>>) {
    let mem_mb = {
        let b = app.borrow();
        b.cached_mem.lock().map(|m| m.total_mb()).unwrap_or(0.0)
    };
    let to_sleep: Vec<u64> = {
        let b = app.borrow();
        if mem_mb > 0.0 {
            b.mem_btn.set_label(&format!("{mem_mb:.0} MB"));
        } else {
            b.mem_btn.set_label("-- MB");
        }
        let auto_secs = b.state.read().unwrap().config.auto_sleep_seconds;
        let active_id = b.active_tab_id;
        if auto_secs > 0 {
            b.tabs
                .iter()
                .filter(|t| {
                    Some(t.id) != active_id
                        && !t.is_sleeping
                        && !t.url.starts_with("shield://")
                        && t.last_active.elapsed().as_secs() >= auto_secs
                })
                .map(|t| t.id)
                .collect()
        } else {
            Vec::new()
        }
    };

    for tid in to_sleep {
        sleep_tab(app, tid);
    }
    sync_chrome_to_active_tab(app);
}

fn toggle_bookmark_active(app: &Rc<RefCell<BrowserApp>>) {
    {
        let (url, title, state) = {
            let b = app.borrow();
            let Some(tab) = b.active_tab() else {
                return;
            };
            (tab.url.clone(), tab.title.clone(), b.state.clone())
        };
        if url.is_empty() || url.starts_with("shield://") {
            return;
        }
        if let Ok(mut w) = state.write() {
            if let Some(pos) = w.config.bookmarks.iter().position(|bm| bm.url == url) {
                w.config.bookmarks.remove(pos);
            } else {
                w.config.bookmarks.push(crate::config::Bookmark { title, url });
            }
            let _ = w.config.save();
        };
    }
    sync_chrome_to_active_tab(app);
}

fn show_tab_context_menu(app: &Rc<RefCell<BrowserApp>>, tab_id: u64, widget: &gtk::Button) {
    let menu = gtk::Menu::new();

    let reload_item = gtk::MenuItem::with_label("Reload Tab");
    let dup_item = gtk::MenuItem::with_label("Duplicate Tab");
    let sleep_item = gtk::MenuItem::with_label("Sleep Tab (Save RAM)");
    let close_item = gtk::MenuItem::with_label("Close Tab");

    {
        let a = Rc::clone(app);
        reload_item.connect_activate(move |_| {
            wake_tab(&a, tab_id);
            if let Some(wv) = a
                .borrow()
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .and_then(|t| t.web_view.clone())
            {
                wv.reload();
            }
        });
    }
    {
        let a = Rc::clone(app);
        dup_item.connect_activate(move |_| {
            let info = a
                .borrow()
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .map(|t| (t.url.clone(), t.is_private));
            if let Some((u, priv_)) = info {
                open_tab(&a, &u, priv_, true);
            }
        });
    }
    {
        let a = Rc::clone(app);
        sleep_item.connect_activate(move |_| sleep_tab(&a, tab_id));
    }
    {
        let a = Rc::clone(app);
        close_item.connect_activate(move |_| close_tab(&a, tab_id));
    }

    menu.append(&reload_item);
    menu.append(&dup_item);
    menu.append(&sleep_item);
    menu.append(&close_item);
    menu.show_all();
    menu.popup_at_widget(widget, gdk::Gravity::South, gdk::Gravity::North, None);
}

fn show_shields_popover(app: &Rc<RefCell<BrowserApp>>, btn: &gtk::Button) {
    let pop = gtk::Popover::new(Some(btn));
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(14);
    vbox.set_margin_end(14);
    vbox.set_width_request(340);

    let (url, page_id) = {
        let b = app.borrow();
        b.active_tab()
            .map(|t| (t.url.clone(), t.page_id))
            .unwrap_or_default()
    };
    let host = extract_host(&url).unwrap_or_else(|| "this site".to_string());

    let (
        shields_on,
        cosmetic_on,
        block_3p_scripts,
        block_remote_fonts,
        strip_on,
        upgrade_on,
        gpc_on,
        stats,
        total_blocked,
        rules_cnt,
    ) = {
        let state = app.borrow().state.clone();
        let st = state.read().unwrap();
        let g = &st.config;
        (
            g.is_shields_enabled_for(Some(&host)),
            g.cosmetic_filtering_enabled,
            g.block_third_party_scripts,
            g.block_remote_fonts,
            g.strip_tracking_params,
            g.upgrade_https,
            g.send_gpc_dnt,
            st.blocked_for_page(page_id),
            st.total_blocked.load(Ordering::Relaxed),
            st.engine.active_rules_count,
        )
    };

    let header_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title_lbl = gtk::Label::new(None);
    title_lbl.set_markup(&format!("<b>uBlock Origin Engine</b> • {}", host));
    title_lbl.set_halign(gtk::Align::Start);
    title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let site_switch = gtk::Switch::new();
    site_switch.set_active(shields_on);
    header_row.pack_start(&title_lbl, true, true, 0);
    header_row.pack_end(&site_switch, false, false, 0);
    vbox.pack_start(&header_row, false, false, 0);

    let stats_lbl = gtk::Label::new(None);
    stats_lbl.set_markup(&format!(
        "<span size='15000' weight='bold' foreground='#ff6b35'>{}</span> blocked on this tab  ({total_blocked} total • {rules_cnt} rules)",
        stats.blocked_count
    ));
    stats_lbl.set_halign(gtk::Align::Start);
    vbox.pack_start(&stats_lbl, false, false, 0);

    {
        let a = Rc::clone(app);
        let h = host.clone();
        site_switch.connect_state_set(move |_, active| {
            {
                let state = a.borrow().state.clone();
                if let Ok(mut w) = state.write() {
                    if active {
                        w.config.disabled_shields_hosts.remove(&h);
                    } else {
                        w.config.disabled_shields_hosts.insert(h.clone());
                    }
                    let _ = w.config.save();
                };
            }
            if let Some(wv) = active_webview(&a) {
                wv.reload();
            }
            sync_chrome_to_active_tab(&a);
            glib::Propagation::Proceed
        });
    }

    let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
    vbox.pack_start(&sep, false, false, 2);

    let picker_btn = gtk::Button::with_label("Block Element on Page (uBO Picker)");
    {
        let a = Rc::clone(app);
        let p = pop.clone();
        picker_btn.connect_clicked(move |_| {
            p.popdown();
            if let Some(wv) = active_webview(&a) {
                wv.evaluate_javascript(
                    element_picker_script(),
                    None,
                    None,
                    gio::Cancellable::NONE,
                    |_| {},
                );
            }
        });
    }
    vbox.pack_start(&picker_btn, false, false, 2);

    // Quick toggles
    let add_toggle = |label: &str, init: bool, on_toggle: Box<dyn Fn(&mut BrowserConfig, bool)>| {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let l = gtk::Label::new(Some(label));
        l.set_halign(gtk::Align::Start);
        let sw = gtk::Switch::new();
        sw.set_active(init);
        let a = Rc::clone(app);
        sw.connect_state_set(move |_, val| {
            if let Ok(mut w) = a.borrow().state.write() {
                on_toggle(&mut w.config, val);
                let _ = w.config.save();
            }
            glib::Propagation::Proceed
        });
        row.pack_start(&l, true, true, 0);
        row.pack_end(&sw, false, false, 0);
        row
    };

    vbox.pack_start(
        &add_toggle(
            "Cosmetic & Scriptlet Filtering",
            cosmetic_on,
            Box::new(|c, v| c.cosmetic_filtering_enabled = v),
        ),
        false,
        false,
        0,
    );
    vbox.pack_start(
        &add_toggle(
            "Block 3rd-Party Scripts (Medium Mode)",
            block_3p_scripts,
            Box::new(|c, v| c.block_third_party_scripts = v),
        ),
        false,
        false,
        0,
    );
    vbox.pack_start(
        &add_toggle(
            "Block Remote Fonts",
            block_remote_fonts,
            Box::new(|c, v| c.block_remote_fonts = v),
        ),
        false,
        false,
        0,
    );
    vbox.pack_start(
        &add_toggle(
            "Strip Tracking Query Params",
            strip_on,
            Box::new(|c, v| c.strip_tracking_params = v),
        ),
        false,
        false,
        0,
    );
    vbox.pack_start(
        &add_toggle(
            "Upgrade HTTP to HTTPS",
            upgrade_on,
            Box::new(|c, v| c.upgrade_https = v),
        ),
        false,
        false,
        0,
    );
    vbox.pack_start(
        &add_toggle(
            "Send GPC & DNT Privacy Headers",
            gpc_on,
            Box::new(|c, v| c.send_gpc_dnt = v),
        ),
        false,
        false,
        0,
    );

    if !stats.recent_blocked.is_empty() {
        let log_lbl = gtk::Label::new(None);
        log_lbl.set_markup("<b>Recently Blocked Requests</b>");
        log_lbl.set_halign(gtk::Align::Start);
        vbox.pack_start(&log_lbl, false, false, 2);

        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.set_min_content_height(110);
        let list_box = gtk::Box::new(gtk::Orientation::Vertical, 3);
        for item in stats.recent_blocked.iter().take(15) {
            let row_lbl = gtk::Label::new(Some(&format!(
                "[{}] {}",
                item.resource_type, item.url
            )));
            row_lbl.set_halign(gtk::Align::Start);
            row_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row_lbl.set_max_width_chars(46);
            row_lbl.set_tooltip_text(Some(&format!("Rule: {}\nURL: {}", item.filter, item.url)));
            list_box.pack_start(&row_lbl, false, false, 0);
        }
        scroll.add(&list_box);
        vbox.pack_start(&scroll, false, false, 0);
    }

    let lists_btn = gtk::Button::with_label("Filter Lists & Custom Rules...");
    {
        let a = Rc::clone(app);
        let p = pop.clone();
        lists_btn.connect_clicked(move |_| {
            p.popdown();
            show_filter_lists_dialog(&a);
        });
    }
    vbox.pack_start(&lists_btn, false, false, 2);

    pop.add(&vbox);
    pop.show_all();
    pop.popup();
}

fn show_memory_popover(app: &Rc<RefCell<BrowserApp>>, btn: &gtk::Button) {
    let pop = gtk::Popover::new(Some(btn));
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(14);
    vbox.set_margin_end(14);
    vbox.set_width_request(310);

    let mem = measure_browser_memory();
    let (sleeping_count, total_tabs, low_mem, auto_sleep) = {
        let b = app.borrow();
        let g = b.state.read().unwrap();
        let sleeping = b.tabs.iter().filter(|t| t.is_sleeping).count();
        (
            sleeping,
            b.tabs.len(),
            g.config.low_memory_mode,
            g.config.auto_sleep_seconds,
        )
    };

    let head = gtk::Label::new(None);
    head.set_markup("<b>Memory Saver Telemetry</b>");
    head.set_halign(gtk::Align::Start);
    vbox.pack_start(&head, false, false, 0);

    let breakdown = gtk::Label::new(Some(&format!(
        "Total RAM: {:.1} MB\nMain UI + Adblock Engine: {:.1} MB\nWebKit Processes ({}): {:.1} MB\nTabs: {} total ({} sleeping)",
        mem.total_mb(),
        mem.main_mb(),
        mem.webkit_proc_count,
        mem.webkit_mb(),
        total_tabs,
        sleeping_count
    )));
    breakdown.set_halign(gtk::Align::Start);
    vbox.pack_start(&breakdown, false, false, 0);

    let sleep_all_btn = gtk::Button::with_label("Sleep All Inactive Tabs Now");
    {
        let a = Rc::clone(app);
        let p = pop.clone();
        sleep_all_btn.connect_clicked(move |_| {
            let ids: Vec<u64> = {
                let b = a.borrow();
                let active = b.active_tab_id;
                b.tabs
                    .iter()
                    .filter(|t| Some(t.id) != active && !t.is_sleeping)
                    .map(|t| t.id)
                    .collect()
            };
            for id in ids {
                sleep_tab(&a, id);
            }
            p.popdown();
        });
    }
    vbox.pack_start(&sleep_all_btn, false, false, 2);

    // Low memory toggle
    let low_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let low_lbl = gtk::Label::new(Some("Low-Memory Cache & GC Mode"));
    low_lbl.set_halign(gtk::Align::Start);
    let low_sw = gtk::Switch::new();
    low_sw.set_active(low_mem);
    {
        let a = Rc::clone(app);
        low_sw.connect_state_set(move |_, val| {
            let b = a.borrow();
            let limit = {
                let mut w = b.state.write().unwrap();
                w.config.low_memory_mode = val;
                let _ = w.config.save();
                w.config.memory_limit_mb
            };
            apply_memory_pressure_settings(limit, val);
            configure_web_context_memory(&b.web_context, val);
            glib::Propagation::Proceed
        });
    }
    low_row.pack_start(&low_lbl, true, true, 0);
    low_row.pack_end(&low_sw, false, false, 0);
    vbox.pack_start(&low_row, false, false, 0);

    // Auto sleep timer combo
    let timer_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let timer_lbl = gtk::Label::new(Some("Auto-Sleep Inactive Tabs:"));
    let combo = gtk::ComboBoxText::new();
    combo.append(Some("0"), "Off");
    combo.append(Some("60"), "1 min");
    combo.append(Some("300"), "5 min");
    combo.append(Some("900"), "15 min");
    let active_key = match auto_sleep {
        0 => "0",
        60 => "60",
        900 => "900",
        _ => "300",
    };
    combo.set_active_id(Some(active_key));
    {
        let a = Rc::clone(app);
        combo.connect_changed(move |c| {
            if let Some(id) = c.active_id() {
                if let Ok(secs) = id.parse::<u64>() {
                    if let Ok(mut w) = a.borrow().state.write() {
                        w.config.auto_sleep_seconds = secs;
                        let _ = w.config.save();
                    }
                }
            }
        });
    }
    timer_row.pack_start(&timer_lbl, true, true, 0);
    timer_row.pack_end(&combo, false, false, 0);
    vbox.pack_start(&timer_row, false, false, 0);

    pop.add(&vbox);
    pop.show_all();
    pop.popup();
}

fn build_search_engine_section(app: &Rc<RefCell<BrowserApp>>) -> gtk::Box {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 6);

    let header = gtk::Label::new(None);
    header.set_markup("<b>Search Engine</b>");
    header.set_halign(gtk::Align::Start);
    section.pack_start(&header, false, false, 0);

    let add_engine_row =
        |label_text: &str, initial: SearchEngine, on_change: Box<dyn Fn(SearchEngine)>| {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let lbl = gtk::Label::new(Some(label_text));
            lbl.set_halign(gtk::Align::Start);
            let combo = gtk::ComboBoxText::new();
            combo.append(Some(SearchEngine::BraveSearch.id()), SearchEngine::BraveSearch.label());
            combo.append(Some(SearchEngine::DuckDuckGo.id()), SearchEngine::DuckDuckGo.label());
            combo.set_active_id(Some(initial.id()));
            combo.connect_changed(move |c| {
                if let Some(id) = c.active_id() {
                    if let Some(engine) = SearchEngine::from_id(id.as_str()) {
                        on_change(engine);
                    }
                }
            });
            row.pack_start(&lbl, true, true, 0);
            row.pack_end(&combo, false, false, 0);
            row
        };

    let (normal_engine, private_engine) = {
        let g = app.borrow().state.read().unwrap();
        (g.config.search_engine, g.config.private_search_engine)
    };

    {
        let a = Rc::clone(app);
        section.pack_start(
            &add_engine_row(
                "Normal Tab Search Engine:",
                normal_engine,
                Box::new(move |engine| {
                    if let Ok(mut w) = a.borrow().state.write() {
                        w.config.search_engine = engine;
                        let _ = w.config.save();
                    }
                }),
            ),
            false,
            false,
            0,
        );
    }
    {
        let a = Rc::clone(app);
        section.pack_start(
            &add_engine_row(
                "Private Tab Search Engine:",
                private_engine,
                Box::new(move |engine| {
                    if let Ok(mut w) = a.borrow().state.write() {
                        w.config.private_search_engine = engine;
                        let _ = w.config.save();
                    }
                }),
            ),
            false,
            false,
            0,
        );
    }

    section
}

fn show_search_engine_popover(app: &Rc<RefCell<BrowserApp>>, btn: &gtk::Button) {
    let pop = gtk::Popover::new(Some(btn));
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 4);
    vbox.set_margin_top(10);
    vbox.set_margin_bottom(10);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);
    vbox.set_width_request(300);
    vbox.pack_start(&build_search_engine_section(app), false, false, 0);
    pop.add(&vbox);
    pop.show_all();
    pop.popup();
}

fn show_main_menu_popover(app: &Rc<RefCell<BrowserApp>>, btn: &gtk::Button) {
    let pop = gtk::Popover::new(Some(btn));
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 4);
    vbox.set_margin_top(8);
    vbox.set_margin_bottom(8);
    vbox.set_margin_start(8);
    vbox.set_margin_end(8);
    vbox.set_width_request(230);

    let add_item = |label: &str, cb: Box<dyn Fn()>| {
        let b = gtk::Button::with_label(label);
        b.set_relief(gtk::ReliefStyle::None);
        if let Some(child) = b.child() {
            if let Ok(lbl) = child.downcast::<gtk::Label>() {
                lbl.set_xalign(0.0);
            }
        }
        let p = pop.clone();
        b.connect_clicked(move |_| {
            p.popdown();
            cb();
        });
        b
    };

    {
        let a = Rc::clone(app);
        vbox.pack_start(
            &add_item("New Tab (Ctrl+T)", Box::new(move || open_tab(&a, "shield://home", false, true))),
            false,
            false,
            0,
        );
    }
    {
        let a = Rc::clone(app);
        vbox.pack_start(
            &add_item(
                "New Private Tab (Ctrl+Shift+N)",
                Box::new(move || open_tab(&a, "shield://home", true, true)),
            ),
            false,
            false,
            0,
        );
    }
    {
        let a = Rc::clone(app);
        vbox.pack_start(
            &add_item(
                "Find in Page (Ctrl+F)",
                Box::new(move || {
                    let b = a.borrow();
                    b.find_bar.show_all();
                    b.find_entry.grab_focus();
                }),
            ),
            false,
            false,
            0,
        );
    }
    {
        let a = Rc::clone(app);
        vbox.pack_start(
            &add_item(
                "Filter Lists & Settings...",
                Box::new(move || show_filter_lists_dialog(&a)),
            ),
            false,
            false,
            0,
        );
    }
    {
        let a = Rc::clone(app);
        vbox.pack_start(
            &add_item(
                "Bookmarks & History...",
                Box::new(move || show_bookmarks_history_dialog(&a)),
            ),
            false,
            false,
            0,
        );
    }
    {
        let a = Rc::clone(app);
        vbox.pack_start(
            &add_item(
                "Developer Tools (F12)",
                Box::new(move || {
                    if let Some(wv) = active_webview(&a) {
                        if let Some(insp) = wv.inspector() {
                            insp.show();
                        }
                    }
                }),
            ),
            false,
            false,
            0,
        );
    }

    pop.add(&vbox);
    pop.show_all();
    pop.popup();
}

fn show_filter_lists_dialog(app: &Rc<RefCell<BrowserApp>>) {
    let parent = app.borrow().window.clone();
    let dialog = gtk::Dialog::with_buttons(
        Some("Adblock Filter Lists & Browser Settings"),
        Some(&parent),
        gtk::DialogFlags::MODAL,
        &[("Close", gtk::ResponseType::Close)],
    );
    dialog.set_default_size(640, 520);

    let area = dialog.content_area();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 10);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(14);
    vbox.set_margin_end(14);

    // Personal search engine selection (normal + private tabs)
    vbox.pack_start(&build_search_engine_section(app), false, false, 0);

    // Filter lists header + Update button
    let fl_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let fl_title = gtk::Label::new(None);
    fl_title.set_markup("<b>uBlock Origin Filter Lists (ABP / uBO Syntax)</b>");
    fl_title.set_halign(gtk::Align::Start);
    let status_lbl = gtk::Label::new(Some("Ready (built-in uBO baseline active)"));
    let update_btn = gtk::Button::with_label("Download / Update Full Lists");
    fl_head.pack_start(&fl_title, true, true, 0);
    fl_head.pack_end(&update_btn, false, false, 0);
    vbox.pack_start(&fl_head, false, false, 0);
    status_lbl.set_halign(gtk::Align::Start);
    vbox.pack_start(&status_lbl, false, false, 0);

    // List rows
    let lists_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    lists_scroll.set_min_content_height(150);
    let lists_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let lists_snapshot = app.borrow().state.read().unwrap().config.filter_lists.clone();
    for fl in &lists_snapshot {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let chk = gtk::CheckButton::with_label(&format!(
            "{} ({} rules)",
            fl.name, fl.rule_count
        ));
        chk.set_active(fl.enabled);
        let fl_id = fl.id.clone();
        let a = Rc::clone(app);
        chk.connect_toggled(move |c| {
            let active = c.is_active();
            let a_c = Rc::clone(&a);
            if let Ok(mut w) = a_c.borrow().state.write() {
                if let Some(item) = w.config.filter_lists.iter_mut().find(|x| x.id == fl_id) {
                    item.enabled = active;
                }
                let _ = w.config.save();
                let cfg_clone = w.config.clone();
                let fp = compute_config_fingerprint(&cfg_clone);
                w.engine = ShieldEngine::build_fresh(&cfg_clone, fp);
            };
        });
        row.pack_start(&chk, true, true, 0);
        lists_box.pack_start(&row, false, false, 0);
    }
    lists_scroll.add(&lists_box);
    vbox.pack_start(&lists_scroll, false, false, 0);

    // Update all lists button handler
    {
        let a = Rc::clone(app);
        let st_lbl = status_lbl.clone();
        let btn = update_btn.clone();
        update_btn.connect_clicked(move |_| {
            btn.set_sensitive(false);
            st_lbl.set_text("Downloading EasyList, EasyPrivacy, uBlock Filters...");
            let lists = a.borrow().state.read().unwrap().config.filter_lists.clone();
            let state_arc = a.borrow().state.clone();
            let st_lbl_c = st_lbl.clone();
            let btn_c = btn.clone();

            let (tx, rx) = std::sync::mpsc::channel::<(Vec<(String, usize)>, Vec<String>)>();
            std::thread::spawn(move || {
                let mut counts = Vec::new();
                let mut errors = Vec::new();
                for fl in lists.iter().filter(|l| l.enabled) {
                    match download_filter_list(fl) {
                        Ok(n) => counts.push((fl.id.clone(), n)),
                        Err(e) => errors.push(e),
                    }
                }
                let _ = tx.send((counts, errors));
            });

            glib::timeout_add_local(Duration::from_millis(200), move || {
                if let Ok((counts, errors)) = rx.try_recv() {
                    if let Ok(mut w) = state_arc.write() {
                        for (id, n) in &counts {
                            if let Some(item) =
                                w.config.filter_lists.iter_mut().find(|x| &x.id == id)
                            {
                                item.rule_count = *n;
                                item.last_updated = Some("updated".to_string());
                            }
                        }
                        let _ = w.config.save();
                        let cfg_clone = w.config.clone();
                        let fp = compute_config_fingerprint(&cfg_clone);
                        let new_engine = ShieldEngine::build_fresh(&cfg_clone, fp);
                        let total_rules = new_engine.active_rules_count;
                        let serialized = new_engine.engine.serialize();
                        let _ = std::fs::write(BrowserConfig::engine_cache_path(), serialized);
                        let _ = std::fs::write(
                            BrowserConfig::data_dir().join("engine.meta"),
                            fp.to_string(),
                        );
                        w.set_engine(new_engine);
                        if errors.is_empty() {
                            st_lbl_c.set_text(&format!(
                                "Updated {} lists — {} active Brave rules loaded!",
                                counts.len(),
                                total_rules
                            ));
                        } else {
                            st_lbl_c.set_text(&format!(
                                "Updated {} lists ({} errors: {})",
                                counts.len(),
                                errors.len(),
                                errors.join("; ")
                            ));
                        }
                    }
                    btn_c.set_sensitive(true);
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        });
    }

    // Custom ABP/uBO rules editor
    let cr_lbl = gtk::Label::new(None);
    cr_lbl.set_markup("<b>Custom Adblock Rules</b> (e.g. <code>||ads.example.com^</code> or <code>##.annoying-banner</code>)");
    cr_lbl.set_halign(gtk::Align::Start);
    vbox.pack_start(&cr_lbl, false, false, 0);

    let cr_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    cr_scroll.set_min_content_height(110);
    let cr_view = gtk::TextView::new();
    let existing_custom = app
        .borrow()
        .state
        .read()
        .unwrap()
        .config
        .custom_rules
        .join("\n");
    if let Some(buf) = cr_view.buffer() {
        buf.set_text(&existing_custom);
    }
    cr_scroll.add(&cr_view);
    vbox.pack_start(&cr_scroll, true, true, 0);

    let rules_btn_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let import_btn = gtk::Button::with_label("Import uBlock .txt...");
    let apply_rules_btn = gtk::Button::with_label("Apply Custom Rules");
    {
        let tv = cr_view.clone();
        let dlg = dialog.clone();
        import_btn.connect_clicked(move |_| {
            let fc = gtk::FileChooserDialog::with_buttons(
                Some("Import uBlock Origin Filters (.txt)"),
                Some(&dlg),
                gtk::FileChooserAction::Open,
                &[
                    ("Cancel", gtk::ResponseType::Cancel),
                    ("Import", gtk::ResponseType::Accept),
                ],
            );
            if fc.run() == gtk::ResponseType::Accept {
                if let Some(path) = fc.filename() {
                    if let Ok(content) = std::fs::read_to_string(&path) {
                        if let Some(buf) = tv.buffer() {
                            let (start, end) = buf.bounds();
                            let existing = buf
                                .text(&start, &end, false)
                                .map(|s| s.to_string())
                                .unwrap_or_default();
                            let combined = if existing.trim().is_empty() {
                                content
                            } else {
                                format!("{existing}\n{content}")
                            };
                            buf.set_text(&combined);
                        }
                    }
                }
            }
            fc.close();
        });
    }
    {
        let a = Rc::clone(app);
        let tv = cr_view.clone();
        let st_lbl = status_lbl.clone();
        apply_rules_btn.connect_clicked(move |_| {
            let text = tv
                .buffer()
                .map(|b| {
                    let (start, end) = b.bounds();
                    b.text(&start, &end, false)
                        .map(|s| s.to_string())
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            let rules: Vec<String> = text
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if let Ok(mut w) = a.borrow().state.write() {
                w.config.custom_rules = rules;
                let _ = w.config.save();
                let cfg_clone = w.config.clone();
                let fp = compute_config_fingerprint(&cfg_clone);
                w.engine = ShieldEngine::build_fresh(&cfg_clone, fp);
                st_lbl.set_text(&format!(
                    "Applied! {} active uBlock rules.",
                    w.engine.active_rules_count
                ));
            }
        });
    }
    rules_btn_row.pack_start(&import_btn, false, false, 0);
    rules_btn_row.pack_start(&apply_rules_btn, true, true, 0);
    vbox.pack_start(&rules_btn_row, false, false, 0);

    area.pack_start(&vbox, true, true, 0);
    dialog.show_all();
    dialog.run();
    dialog.close();
}

fn show_extensions_popover(app: &Rc<RefCell<BrowserApp>>, btn: &gtk::Button) {
    let pop = gtk::Popover::new(Some(btn));
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 6);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(10);
    vbox.set_margin_start(14);
    vbox.set_margin_end(14);
    vbox.set_width_request(270);

    let title = gtk::Label::new(None);
    title.set_markup("<b>Extensions</b>");
    title.set_halign(gtk::Align::Start);
    vbox.pack_start(&title, false, false, 2);

    let sub = gtk::Label::new(Some("Installed user extensions"));
    sub.set_halign(gtk::Align::Start);
    sub.set_opacity(0.65);
    vbox.pack_start(&sub, false, false, 2);

    let exts = Rc::new(RefCell::new(crate::extensions::load_extensions()));
    let snapshot = exts.borrow().clone();
    for (idx, ext) in snapshot.iter().enumerate() {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let name = gtk::Label::new(Some(&ext.name));
        name.set_halign(gtk::Align::Start);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let sw = gtk::Switch::new();
        sw.set_active(ext.enabled);
        let exts_t = Rc::clone(&exts);
        let a_t = Rc::clone(app);
        sw.connect_state_set(move |_, active| {
            {
                let mut g = exts_t.borrow_mut();
                if let Some(e) = g.get_mut(idx) {
                    e.enabled = active;
                }
                crate::extensions::save_extensions(&g);
            }
            if let Some(wv) = active_webview(&a_t) {
                wv.reload();
            }
            glib::Propagation::Proceed
        });
        row.pack_start(&name, true, true, 0);
        row.pack_end(&sw, false, false, 0);
        vbox.pack_start(&row, false, false, 2);
    }

    let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
    vbox.pack_start(&sep, false, false, 4);

    let manage_btn = gtk::Button::with_label("Manage extensions");
    manage_btn.set_relief(gtk::ReliefStyle::None);
    {
        let a = Rc::clone(app);
        let p = pop.clone();
        manage_btn.connect_clicked(move |_| {
            p.popdown();
            show_extensions_dialog(&a);
        });
    }
    vbox.pack_start(&manage_btn, false, false, 0);

    pop.add(&vbox);
    pop.show_all();
    pop.popup();
}

fn show_extensions_dialog(app: &Rc<RefCell<BrowserApp>>) {
    let parent = app.borrow().window.clone();
    let dialog = gtk::Dialog::with_buttons(
        Some("Extensions"),
        Some(&parent),
        gtk::DialogFlags::MODAL,
        &[("Close", gtk::ResponseType::Close)],
    );
    dialog.set_default_size(520, 380);
    let area = dialog.content_area();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 10);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(14);
    vbox.set_margin_end(14);

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title = gtk::Label::new(None);
    title.set_markup("<b>Installed Extensions</b> (.user.js / .js / .css)");
    title.set_halign(gtk::Align::Start);
    let install_btn = gtk::Button::with_label("Install file (.js/.css)");
    let import_dir_btn = gtk::Button::with_label("Import Chrome/Brave Folder");
    header.pack_start(&title, true, true, 0);
    header.pack_end(&import_dir_btn, false, false, 0);
    header.pack_end(&install_btn, false, false, 0);
    vbox.pack_start(&header, false, false, 0);

    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_vexpand(true);
    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let exts = Rc::new(RefCell::new(crate::extensions::load_extensions()));

    let list_c = list_box.clone();
    let exts_c = Rc::clone(&exts);
    let a_reload = Rc::clone(app);
    let rebuild = Rc::new(move || {
        for ch in list_c.children() {
            list_c.remove(&ch);
        }
        let snapshot = exts_c.borrow().clone();
        for (idx, ext) in snapshot.iter().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let meta = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let name = gtk::Label::new(None);
            name.set_markup(&format!("<b>{}</b>  <span size='small' foreground='#9ba3b5'>{}</span>", ext.name, ext.kind.to_uppercase()));
            name.set_halign(gtk::Align::Start);
            let desc = gtk::Label::new(Some(&ext.description));
            desc.set_halign(gtk::Align::Start);
            desc.set_opacity(0.75);
            meta.pack_start(&name, false, false, 0);
            meta.pack_start(&desc, false, false, 0);

            let sw = gtk::Switch::new();
            sw.set_active(ext.enabled);
            let exts_t = Rc::clone(&exts_c);
            let a_t = Rc::clone(&a_reload);
            sw.connect_state_set(move |_, active| {
                {
                    let mut g = exts_t.borrow_mut();
                    if let Some(e) = g.get_mut(idx) {
                        e.enabled = active;
                    }
                    crate::extensions::save_extensions(&g);
                }
                if let Some(wv) = active_webview(&a_t) {
                    wv.reload();
                }
                glib::Propagation::Proceed
            });
            row.pack_start(&meta, true, true, 0);
            row.pack_end(&sw, false, false, 0);
            list_c.pack_start(&row, false, false, 0);
        }
        list_c.show_all();
    });
    rebuild();

    {
        let dlg = dialog.clone();
        let exts_i = Rc::clone(&exts);
        let rebuild_i = Rc::clone(&rebuild);
        install_btn.connect_clicked(move |_| {
            let fc = gtk::FileChooserDialog::with_buttons(
                Some("Install Extension (.user.js / .js / .css)"),
                Some(&dlg),
                gtk::FileChooserAction::Open,
                &[
                    ("Cancel", gtk::ResponseType::Cancel),
                    ("Install", gtk::ResponseType::Accept),
                ],
            );
            if fc.run() == gtk::ResponseType::Accept {
                if let Some(path) = fc.filename() {
                    if let Ok(entry) = crate::extensions::install_extension_from_file(&path) {
                        let mut g = exts_i.borrow_mut();
                        g.retain(|x| x.id != entry.id);
                        g.push(entry);
                        crate::extensions::save_extensions(&g);
                        drop(g);
                        rebuild_i();
                    }
                }
            }
            fc.close();
        });
    }

    {
        let dlg = dialog.clone();
        let exts_d = Rc::clone(&exts);
        let rebuild_d = Rc::clone(&rebuild);
        import_dir_btn.connect_clicked(move |_| {
            let fc = gtk::FileChooserDialog::with_buttons(
                Some("Select Unpacked Chrome/Brave Extension Folder"),
                Some(&dlg),
                gtk::FileChooserAction::SelectFolder,
                &[
                    ("Cancel", gtk::ResponseType::Cancel),
                    ("Import", gtk::ResponseType::Accept),
                ],
            );
            if fc.run() == gtk::ResponseType::Accept {
                if let Some(dir) = fc.filename() {
                    match crate::extensions::install_unpacked_extension_dir(&dir) {
                        Ok(entry) => {
                            let mut g = exts_d.borrow_mut();
                            g.retain(|x| x.id != entry.id);
                            g.push(entry);
                            crate::extensions::save_extensions(&g);
                            drop(g);
                            rebuild_d();
                        }
                        Err(err) => {
                            let md = gtk::MessageDialog::new(
                                Some(&dlg),
                                gtk::DialogFlags::MODAL,
                                gtk::MessageType::Error,
                                gtk::ButtonsType::Ok,
                                &err,
                            );
                            md.run();
                            md.close();
                        }
                    }
                }
            }
            fc.close();
        });
    }

    scroll.add(&list_box);
    vbox.pack_start(&scroll, true, true, 0);
    area.pack_start(&vbox, true, true, 0);
    dialog.show_all();
    dialog.run();
    dialog.close();
}

fn show_passwords_dialog(app: &Rc<RefCell<BrowserApp>>) {
    let parent = app.borrow().window.clone();
    let dialog = gtk::Dialog::with_buttons(
        Some("Password Manager"),
        Some(&parent),
        gtk::DialogFlags::MODAL,
        &[("Close", gtk::ResponseType::Close)],
    );
    dialog.set_default_size(560, 420);
    let area = dialog.content_area();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 10);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(14);
    vbox.set_margin_end(14);

    let title = gtk::Label::new(None);
    title.set_markup("<b>Saved Passwords</b>");
    title.set_halign(gtk::Align::Start);
    vbox.pack_start(&title, false, false, 0);

    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Search passwords"));
    vbox.pack_start(&search, false, false, 0);

    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_vexpand(true);
    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let pws = Rc::new(RefCell::new(crate::passwords::load_passwords()));

    let list_c = list_box.clone();
    let pws_c = Rc::clone(&pws);
    let rebuild = Rc::new(move |filter: &str| {
        for ch in list_c.children() {
            list_c.remove(&ch);
        }
        let q = filter.to_lowercase();
        let snapshot = pws_c.borrow().clone();
        let mut shown = 0;
        for (idx, item) in snapshot.iter().enumerate() {
            if !q.is_empty()
                && !item.host.to_lowercase().contains(&q)
                && !item.username.to_lowercase().contains(&q)
            {
                continue;
            }
            shown += 1;
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let lbl = gtk::Label::new(None);
            lbl.set_markup(&format!(
                "<b>{}</b>  <span size='small' foreground='#8fa1a1'>{}</span>",
                item.host, item.username
            ));
            lbl.set_halign(gtk::Align::Start);

            let copy_btn = gtk::Button::with_label("Copy");
            let pw_val = item.password.clone();
            copy_btn.connect_clicked(move |_| {
                let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
                cb.set_text(&pw_val);
            });

            let del_btn = gtk::Button::with_label("Delete");
            let pws_d = Rc::clone(&pws_c);
            let list_d = list_c.clone();
            del_btn.connect_clicked(move |_| {
                let mut g = pws_d.borrow_mut();
                if idx < g.len() {
                    g.remove(idx);
                    crate::passwords::save_passwords(&g);
                }
                let _ = &list_d;
            });

            row.pack_start(&lbl, true, true, 0);
            row.pack_end(&del_btn, false, false, 0);
            row.pack_end(&copy_btn, false, false, 0);
            list_c.pack_start(&row, false, false, 0);
        }
        if shown == 0 {
            let empty = gtk::Label::new(Some("No saved passwords yet. Sign in on any site to save."));
            empty.set_opacity(0.65);
            list_c.pack_start(&empty, false, false, 8);
        }
        list_c.show_all();
    });
    rebuild("");

    {
        let rebuild_s = Rc::clone(&rebuild);
        search.connect_search_changed(move |e| {
            rebuild_s(e.text().as_str());
        });
    }

    scroll.add(&list_box);
    vbox.pack_start(&scroll, true, true, 0);
    area.pack_start(&vbox, true, true, 0);
    dialog.show_all();
    dialog.run();
    dialog.close();
}

fn show_bookmarks_history_dialog(app: &Rc<RefCell<BrowserApp>>) {
    let parent = app.borrow().window.clone();
    let dialog = gtk::Dialog::with_buttons(
        Some("Bookmarks & History"),
        Some(&parent),
        gtk::DialogFlags::MODAL,
        &[("Close", gtk::ResponseType::Close)],
    );
    dialog.set_default_size(560, 440);

    let notebook = gtk::Notebook::new();

    let (bookmarks, history) = {
        let state = app.borrow().state.clone();
        let g = state.read().unwrap();
        (g.config.bookmarks.clone(), g.config.history.clone())
    };

    // Bookmarks tab
    let bm_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let bm_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    bm_box.set_margin_top(8);
    bm_box.set_margin_start(8);
    bm_box.set_margin_end(8);
    for bm in bookmarks {
        let btn = gtk::Button::with_label(&format!("★ {} — {}", bm.title, bm.url));
        btn.set_relief(gtk::ReliefStyle::None);
        let a = Rc::clone(app);
        let d = dialog.clone();
        let u = bm.url.clone();
        btn.connect_clicked(move |_| {
            open_tab(&a, &u, false, true);
            d.close();
        });
        bm_box.pack_start(&btn, false, false, 0);
    }
    bm_scroll.add(&bm_box);
    notebook.append_page(&bm_scroll, Some(&gtk::Label::new(Some("Bookmarks"))));

    // History tab
    let hist_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let hist_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    hist_box.set_margin_top(8);
    hist_box.set_margin_start(8);
    hist_box.set_margin_end(8);
    for h in history.into_iter().take(100) {
        let btn = gtk::Button::with_label(&format!("{} — {}", h.title, h.url));
        btn.set_relief(gtk::ReliefStyle::None);
        let a = Rc::clone(app);
        let d = dialog.clone();
        let u = h.url.clone();
        btn.connect_clicked(move |_| {
            open_tab(&a, &u, false, true);
            d.close();
        });
        hist_box.pack_start(&btn, false, false, 0);
    }
    hist_scroll.add(&hist_box);
    notebook.append_page(&hist_scroll, Some(&gtk::Label::new(Some("History"))));

    dialog.content_area().pack_start(&notebook, true, true, 0);
    dialog.show_all();
    dialog.run();
    dialog.close();
}
