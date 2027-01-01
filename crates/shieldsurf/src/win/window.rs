use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::{Rc, Weak};
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};
use std::time::Instant;

use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWINDOWATTRIBUTE, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, UpdateWindow,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_MEDIUM,
    FW_NORMAL, HBRUSH, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETMARGINS, EM_SETCUEBANNER, EM_SETSEL, ODS_DISABLED, ODS_SELECTED,
    ODT_BUTTON, WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_A, VK_CONTROL,
    VK_ESCAPE, VK_RETURN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetAncestor, GetClientRect, GetCursorPos, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, KillTimer, LoadCursorW, MoveWindow,
    PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, TrackPopupMenu, TranslateMessage, BN_CLICKED,
    BS_OWNERDRAW, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, EC_LEFTMARGIN,
    EC_RIGHTMARGIN, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL, ES_LEFT, GA_ROOT, GWLP_USERDATA,
    HMENU, IDC_ARROW, MA_NOACTIVATE, MF_SEPARATOR, MF_STRING, MINMAXINFO, MSG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSEXW,
    WM_CHAR, WM_COMMAND, WM_CONTEXTMENU, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_DESTROY,
    WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE,
    WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_SETFOCUS, WM_SETFONT, WM_SIZE, WM_SYSKEYDOWN,
    WM_TIMER, WS_CHILD, WS_CLIPCHILDREN, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
    WS_POPUP, WS_TABSTOP, WS_VISIBLE,
};

use crate::config::{BrowserConfig, SearchEngine};
use crate::ipc::SharedShieldState;
use crate::win::runtime::{show_message_box, wide_null};
use crate::win::webview::{
    is_key_down, ShortcutAction, TabWebView, WM_APP_NEW_WINDOW, WM_APP_SEARCH_ENGINE_CHANGED,
    WM_APP_SHORTCUT, WM_APP_SYNC_CHROME, WM_APP_ZOOM_CHANGED, WM_APP_ZOOM_HIDE,
};

const WINDOW_CLASS_NAME: &str = "ShieldSurfMainWindow";
const ZOOM_POPUP_CLASS_NAME: &str = "ShieldSurfZoomPopup";
const OMNIBOX_SUBCLASS_ID: usize = 1;
const SMOKE_TIMER_ID: usize = 1001;
const AUTO_SLEEP_TIMER_ID: usize = 1002;
const ZOOM_POPUP_TIMER_ID: usize = 1003;

const ID_BTN_BACK: u16 = 101;
const ID_BTN_FORWARD: u16 = 102;
const ID_BTN_RELOAD: u16 = 103;
const ID_BTN_HOME: u16 = 104;
const ID_OMNIBOX: u16 = 105;
const ID_BTN_SHIELD: u16 = 106;
const ID_BTN_PRIVATE: u16 = 107;
const ID_BTN_SEARCH: u16 = 108;
const ID_BTN_MENU: u16 = 109;

const ID_MENU_NEW_TAB: u16 = 500;
const ID_MENU_NEW_PRIVATE: u16 = 501;
const ID_MENU_SEARCH_ENGINE: u16 = 502;
const ID_MENU_SHIELDS: u16 = 503;
const ID_MENU_FILTER_LISTS: u16 = 504;
const ID_MENU_FIND: u16 = 505;
const ID_MENU_ZOOM_IN: u16 = 506;
const ID_MENU_ZOOM_OUT: u16 = 507;
const ID_MENU_ZOOM_RESET: u16 = 508;
const ID_MENU_DEVTOOLS: u16 = 509;
const ID_MENU_SLEEP: u16 = 510;
const ID_MENU_SLEEP_ALL: u16 = 511;
const ID_CTX_SLEEP: u16 = 600;
const ID_CTX_SLEEP_ALL: u16 = 601;
const ID_CTX_DUPLICATE: u16 = 602;
const ID_CTX_CLOSE: u16 = 603;

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

// Dark theme palette matching ShieldSurf's dark aesthetic (#111827 / #1e1e2e + teal/purple accents).
const COLOR_BG: COLORREF = rgb(0x11, 0x18, 0x27);
const COLOR_BG_PRIVATE: COLORREF = rgb(0x1b, 0x11, 0x2b);
const COLOR_TOOLBAR: COLORREF = rgb(0x1b, 0x23, 0x33);
const COLOR_TOOLBAR_PRIVATE: COLORREF = rgb(0x24, 0x16, 0x38);
const COLOR_BORDER: COLORREF = rgb(0x2a, 0x36, 0x4b);
const COLOR_TAB_ACTIVE: COLORREF = rgb(0x24, 0x30, 0x46);
const COLOR_TAB_INACTIVE: COLORREF = rgb(0x16, 0x1e, 0x2e);
const COLOR_TAB_HOVER: COLORREF = rgb(0x1f, 0x2a, 0x3d);
const COLOR_TAB_PRIVATE_ACTIVE: COLORREF = rgb(0x3a, 0x22, 0x56);
const COLOR_TAB_PRIVATE_INACTIVE: COLORREF = rgb(0x23, 0x17, 0x35);
const COLOR_TAB_PRIVATE_HOVER: COLORREF = rgb(0x2e, 0x1d, 0x45);
const COLOR_TAB_SLEEPING: COLORREF = rgb(0x0d, 0x11, 0x19);
const COLOR_ACCENT_NORMAL: COLORREF = rgb(0x52, 0xa3, 0xa3);
const COLOR_ACCENT_PRIVATE: COLORREF = rgb(0xa8, 0x55, 0xf7);
const COLOR_OMNIBOX_BG: COLORREF = rgb(0x0f, 0x17, 0x2a);
const COLOR_OMNIBOX_BORDER: COLORREF = rgb(0x33, 0x41, 0x55);
const COLOR_BTN_HOVER: COLORREF = rgb(0x29, 0x35, 0x48);
const COLOR_BTN_PRESSED: COLORREF = rgb(0x33, 0x41, 0x55);
const COLOR_PRIVATE_BTN_BG: COLORREF = rgb(0x32, 0x1d, 0x4a);
const COLOR_TEXT: COLORREF = rgb(0xe5, 0xe7, 0xeb);
const COLOR_TEXT_MUTED: COLORREF = rgb(0x94, 0xa3, 0xb8);
const COLOR_TEXT_DISABLED: COLORREF = rgb(0x4b, 0x55, 0x63);
const COLOR_CLOSE_HOVER: COLORREF = rgb(0xef, 0x44, 0x44);

// Base logical sizes at 96 DPI.
const BASE_TAB_STRIP_H: i32 = 36;
const BASE_TOOLBAR_H: i32 = 42;
const BASE_TAB_MIN_W: i32 = 96;
const BASE_TAB_MAX_W: i32 = 220;
const BASE_NEW_TAB_W: i32 = 30;
const BASE_OMNIBOX_H: i32 = 28;
const BASE_NAV_BTN_W: i32 = 30;
const BASE_SHIELD_BTN_W: i32 = 72;
const BASE_PRIV_BTN_W: i32 = 64;
const BASE_SEARCH_BTN_W: i32 = 60;
const BASE_MENU_BTN_W: i32 = 50;

fn search_engine_button_label(engine: SearchEngine) -> &'static str {
    match engine {
        SearchEngine::DuckDuckGo => "DDG",
        SearchEngine::BraveSearch | SearchEngine::LegacyRedirectToBrave => "Brave",
    }
}

/// Debug-only verification hook gate: returns the mode only when an isolated
/// `SHIELDSURF_DATA_DIR` is set and does not resolve to the real profile folder.
#[cfg(debug_assertions)]
fn isolated_verify_mode(var: &str) -> Option<String> {
    let mode = match std::env::var(var) {
        Ok(mode) if mode == "1" || mode == "2" => mode,
        _ => return None,
    };
    let raw = std::env::var("SHIELDSURF_DATA_DIR").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Ok(given_canon) = std::fs::canonicalize(trimmed) else {
        eprintln!("{var} ignored: SHIELDSURF_DATA_DIR must be an existing isolated directory");
        return None;
    };
    if !given_canon.is_dir() {
        eprintln!("{var} ignored: SHIELDSURF_DATA_DIR is not a directory");
        return None;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) else {
        eprintln!("{var} ignored: LOCALAPPDATA is unavailable, cannot prove profile isolation");
        return None;
    };
    let real = std::path::PathBuf::from(&local).join("shieldsurf");
    let real_canon = std::fs::canonicalize(&real).ok().or_else(|| {
        std::fs::canonicalize(std::path::PathBuf::from(&local))
            .ok()
            .map(|p| p.join("shieldsurf"))
    });
    match real_canon {
        Some(real_canon) if given_canon == real_canon => {
            eprintln!("{var} ignored: SHIELDSURF_DATA_DIR resolves to the real ShieldSurf profile");
            None
        }
        Some(_) => Some(mode),
        None => {
            eprintln!("{var} ignored: cannot resolve the real ShieldSurf profile path");
            None
        }
    }
}

fn scale_dpi(logical: i32, dpi: u32) -> i32 {
    if dpi == 0 {
        logical
    } else {
        ((logical as i64 * dpi as i64) + 48) as i32 / 96
    }
}

fn make_lparam_u16(low: u16, high: u16) -> LPARAM {
    LPARAM(((low as u32) | ((high as u32) << 16)) as isize)
}

fn loword(val: usize) -> u16 {
    (val & 0xFFFF) as u16
}

fn hiword(val: usize) -> u16 {
    ((val >> 16) & 0xFFFF) as u16
}

fn lparam_x(lparam: LPARAM) -> i32 {
    (lparam.0 & 0xFFFF) as i16 as i32
}

fn lparam_y(lparam: LPARAM) -> i32 {
    ((lparam.0 >> 16) & 0xFFFF) as i16 as i32
}

fn pt_in_rect(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

#[derive(Clone)]
struct TabRect {
    pill: RECT,
    close: RECT,
}

struct TabStripLayout {
    strip: RECT,
    tabs: Vec<TabRect>,
    new_tab_btn: RECT,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabHit {
    None,
    Tab(usize),
    Close(usize),
    NewTab,
}

fn compute_tab_layout(client_w: i32, dpi: u32, tab_count: usize) -> TabStripLayout {
    let strip_h = scale_dpi(BASE_TAB_STRIP_H, dpi);
    let pad_x = scale_dpi(8, dpi);
    let pad_top = scale_dpi(5, dpi);
    let gap = scale_dpi(4, dpi);
    let new_w = scale_dpi(BASE_NEW_TAB_W, dpi);
    let close_sz = scale_dpi(18, dpi);
    let close_pad_r = scale_dpi(6, dpi);

    let strip = RECT {
        left: 0,
        top: 0,
        right: client_w.max(0),
        bottom: strip_h,
    };

    let avail = (client_w - pad_x * 2 - new_w - gap).max(0);
    let min_w = scale_dpi(BASE_TAB_MIN_W, dpi);
    let max_w = scale_dpi(BASE_TAB_MAX_W, dpi);
    let tab_w = if tab_count == 0 {
        max_w
    } else {
        let total_gaps = gap * tab_count.saturating_sub(1) as i32;
        let ideal = (avail - total_gaps) / tab_count as i32;
        ideal.clamp(min_w.min((avail - total_gaps).max(32)), max_w)
    };

    let mut x = pad_x;
    let mut tabs = Vec::with_capacity(tab_count);
    for _ in 0..tab_count {
        let pill = RECT {
            left: x,
            top: pad_top,
            right: (x + tab_w).min(client_w - pad_x - new_w - gap).max(x),
            bottom: strip_h,
        };
        let close_top = pad_top + ((strip_h - pad_top) - close_sz) / 2;
        let close = RECT {
            left: (pill.right - close_pad_r - close_sz).max(pill.left + 4),
            top: close_top,
            right: (pill.right - close_pad_r).max(pill.left + 4),
            bottom: close_top + close_sz,
        };
        tabs.push(TabRect { pill, close });
        x = pill.right + gap;
    }

    let btn_top = pad_top + ((strip_h - pad_top) - scale_dpi(24, dpi)) / 2;
    let new_tab_btn = RECT {
        left: x,
        top: btn_top,
        right: (x + new_w).min(client_w - 4).max(x),
        bottom: btn_top + scale_dpi(24, dpi),
    };

    TabStripLayout {
        strip,
        tabs,
        new_tab_btn,
    }
}

fn hit_test_tab_strip(layout: &TabStripLayout, x: i32, y: i32) -> TabHit {
    if !pt_in_rect(&layout.strip, x, y) {
        return TabHit::None;
    }
    if pt_in_rect(&layout.new_tab_btn, x, y) {
        return TabHit::NewTab;
    }
    for (idx, tr) in layout.tabs.iter().enumerate() {
        if pt_in_rect(&tr.pill, x, y) {
            if pt_in_rect(&tr.close, x, y) {
                return TabHit::Close(idx);
            }
            return TabHit::Tab(idx);
        }
    }
    TabHit::None
}

#[derive(Clone, Copy)]
struct Controls {
    btn_back: HWND,
    btn_forward: HWND,
    btn_reload: HWND,
    btn_home: HWND,
    omnibox: HWND,
    btn_shield: HWND,
    btn_private: HWND,
    btn_search: HWND,
    btn_menu: HWND,
}

struct GdiResources {
    bg_brush: HBRUSH,
    toolbar_brush: HBRUSH,
    omnibox_brush: HBRUSH,
    tab_font: HFONT,
    ui_font: HFONT,
    icon_font: HFONT,
}

impl GdiResources {
    fn new(dpi: u32) -> Self {
        let (tab_font, ui_font, icon_font) = create_fonts(dpi);
        Self {
            bg_brush: unsafe { CreateSolidBrush(COLOR_BG) },
            toolbar_brush: unsafe { CreateSolidBrush(COLOR_TOOLBAR) },
            omnibox_brush: unsafe { CreateSolidBrush(COLOR_OMNIBOX_BG) },
            tab_font,
            ui_font,
            icon_font,
        }
    }

    fn recreate_fonts(&mut self, dpi: u32) {
        let (tab_font, ui_font, icon_font) = create_fonts(dpi);
        unsafe {
            if !self.tab_font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.tab_font));
            }
            if !self.ui_font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.ui_font));
            }
            if !self.icon_font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.icon_font));
            }
        }
        self.tab_font = tab_font;
        self.ui_font = ui_font;
        self.icon_font = icon_font;
    }
}

impl Drop for GdiResources {
    fn drop(&mut self) {
        unsafe {
            for obj in [
                HGDIOBJ::from(self.bg_brush),
                HGDIOBJ::from(self.toolbar_brush),
                HGDIOBJ::from(self.omnibox_brush),
                HGDIOBJ::from(self.tab_font),
                HGDIOBJ::from(self.ui_font),
                HGDIOBJ::from(self.icon_font),
            ] {
                if !obj.is_invalid() {
                    let _ = DeleteObject(obj);
                }
            }
        }
    }
}

fn create_fonts(dpi: u32) -> (HFONT, HFONT, HFONT) {
    let face = wide_null("Segoe UI");
    let make = |logical_px: i32, weight: u32| -> HFONT {
        unsafe {
            CreateFontW(
                -scale_dpi(logical_px, dpi),
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                PCWSTR::from_raw(face.as_ptr()),
            )
        }
    };
    (
        make(12, FW_NORMAL.0),
        make(13, FW_NORMAL.0),
        make(15, FW_MEDIUM.0),
    )
}

pub struct WindowManager {
    pub shared_state: Arc<RwLock<SharedShieldState>>,
    environment: RefCell<Option<ICoreWebView2Environment>>,
    windows: RefCell<Vec<Rc<AppWindow>>>,
}

impl WindowManager {
    pub fn new(shared_state: Arc<RwLock<SharedShieldState>>) -> Rc<Self> {
        Rc::new(Self {
            shared_state,
            environment: RefCell::new(None),
            windows: RefCell::new(Vec::new()),
        })
    }

    pub fn set_environment(&self, env: ICoreWebView2Environment) {
        *self.environment.borrow_mut() = Some(env);
    }

    pub fn open_window(
        self: &Rc<Self>,
        is_private: bool,
        initial_url: &str,
    ) -> Result<Rc<AppWindow>, String> {
        let env = self
            .environment
            .borrow()
            .clone()
            .ok_or_else(|| "WebView2 environment is not initialized.".to_string())?;

        let app = AppWindow::create(
            Arc::clone(&self.shared_state),
            Rc::downgrade(self),
            is_private,
        )?;
        app.set_environment(env);
        self.windows.borrow_mut().push(Rc::clone(&app));

        if let Err(err) = app.open_tab(initial_url, is_private) {
            self.windows.borrow_mut().retain(|w| w.hwnd != app.hwnd);
            unsafe {
                let _ = DestroyWindow(app.hwnd);
            }
            return Err(err);
        }
        app.show();
        Ok(app)
    }

    fn on_window_destroyed(&self, hwnd: HWND) {
        self.windows.borrow_mut().retain(|w| w.hwnd != hwnd);
        if self.windows.borrow().is_empty() {
            unsafe { PostQuitMessage(0) };
        }
    }

    pub fn window_count(&self) -> usize {
        self.windows.borrow().len()
    }

    pub fn private_window_count(&self) -> usize {
        self.windows
            .borrow()
            .iter()
            .filter(|w| w.is_private_window)
            .count()
    }

    pub fn sync_all_windows(&self) {
        let all: Vec<Rc<AppWindow>> = self.windows.borrow().clone();
        for win in all {
            win.sync_chrome(false);
            // Re-render any open shield:// page so its search form uses the new engine.
            if let Some(tab) = win.tabs.borrow().get(win.active_index.get()).cloned() {
                if tab.url().starts_with("shield://") {
                    tab.navigate("shield://home", &win.shared_state);
                }
            }
        }
    }

    fn find_window_for_msg(&self, hwnd: HWND) -> Option<Rc<AppWindow>> {
        if hwnd.0.is_null() {
            return self.windows.borrow().first().cloned();
        }
        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
        let windows = self.windows.borrow();
        windows
            .iter()
            .find(|w| w.hwnd == hwnd || (!root.0.is_null() && w.hwnd == root))
            .cloned()
            .or_else(|| windows.first().cloned())
    }

    /// Runs the standard Win32 message loop across all browser windows.
    pub fn run_message_loop(&self) {
        let mut msg = MSG::default();
        loop {
            let res = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if res.0 <= 0 {
                break;
            }

            if msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN {
                let ctrl = is_key_down(VK_CONTROL.0 as i32);
                let shift = is_key_down(VK_SHIFT.0 as i32);
                if let Some(action) = ShortcutAction::match_key(msg.wParam.0 as u16, ctrl, shift) {
                    if let Some(win) = self.find_window_for_msg(msg.hwnd) {
                        win.handle_shortcut(action);
                    }
                    continue;
                }
            }

            unsafe {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }
    }
}

pub struct AppWindow {
    pub hwnd: HWND,
    pub is_private_window: bool,
    pub shared_state: Arc<RwLock<SharedShieldState>>,
    manager: Weak<WindowManager>,
    environment: RefCell<Option<ICoreWebView2Environment>>,
    tabs: RefCell<Vec<TabWebView>>,
    active_index: Cell<usize>,
    next_tab_id: Cell<u64>,
    controls: RefCell<Option<Controls>>,
    gdi: RefCell<GdiResources>,
    dpi: Cell<u32>,
    omnibox_rect: Cell<RECT>,
    omnibox_focused: Cell<bool>,
    hover_hit: Cell<TabHit>,
    tracking_mouse: Cell<bool>,
    pending_new_windows: Rc<RefCell<VecDeque<(String, bool)>>>,
    smoke_timer_active: Cell<bool>,
    destroyed: Cell<bool>,
    /// Auto-sleep interval in seconds (0 = off, 60 = 1 min, 300 = 5 min, 900 = 15 min).
    auto_sleep_secs: Cell<u64>,
    /// Per-tab last-activity timestamps for auto-sleep (parallel to tabs vec).
    tab_last_activity: RefCell<Vec<Instant>>,
    /// Auto-sleep timer armed flag.
    auto_sleep_timer_armed: Cell<bool>,
    /// Tab index that was right-clicked (for tab context menu).
    ctx_menu_tab: Cell<Option<usize>>,
    /// Non-activating zoom popup owned by this window.
    zoom_popup_hwnd: RefCell<Option<HWND>>,
    zoom_popup_percent: Cell<i32>,
    /// Tab whose next ZoomFactorChanged should not raise the popup (sleep/wake restore).
    zoom_popup_silent_tab: Cell<Option<u64>>,
    zoom_popup_mouse_over: Cell<bool>,
    zoom_popup_hover: Cell<i32>,
    zoom_popup_tracking: Cell<bool>,
    zoom_popup_last_interaction: Cell<Instant>,
}

impl AppWindow {
    /// Registers the window class and creates a browser window (initially hidden).
    pub fn create(
        shared_state: Arc<RwLock<SharedShieldState>>,
        manager: Weak<WindowManager>,
        is_private_window: bool,
    ) -> Result<Rc<Self>, String> {
        let hmodule = unsafe { GetModuleHandleW(None) }.map_err(|e| {
            format!("GetModuleHandleW failed: {} (0x{:08X})", e.message(), e.code().0 as u32)
        })?;
        let hinstance = HINSTANCE::from(hmodule);
        let class_name_w = wide_null(WINDOW_CLASS_NAME);
        let title_w = wide_null(if is_private_window {
            "Private — ShieldSurf"
        } else {
            "ShieldSurf"
        });
        let bg_brush = unsafe { CreateSolidBrush(COLOR_BG) };
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: Default::default(),
            hCursor: cursor,
            hbrBackground: bg_brush,
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR::from_raw(class_name_w.as_ptr()),
            hIconSm: Default::default(),
        };
        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 {
            unsafe {
                if !bg_brush.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ::from(bg_brush));
                }
            }
            let err = windows::core::Error::from_win32();
            // 1410 = ERROR_CLASS_ALREADY_EXISTS
            if err.code().0 as u32 != 0x8007_0582 {
                return Err(format!("RegisterClassExW failed: {}", err.message()));
            }
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR::from_raw(class_name_w.as_ptr()),
                PCWSTR::from_raw(title_w.as_ptr()),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1220,
                800,
                None,
                None,
                Some(hinstance),
                None,
            )
        }
        .map_err(|e| {
            format!("CreateWindowExW failed: {} (0x{:08X})", e.message(), e.code().0 as u32)
        })?;

        // Enable dark title bar (Windows 10 2004+ / Windows 11).
        let dark_mode: i32 = 1;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark_mode as *const i32).cast::<c_void>(),
                size_of::<i32>() as u32,
            );
            if is_private_window {
                // DWMWA_BORDER_COLOR (34) on Windows 11: purple frame for private windows.
                let border = COLOR_ACCENT_PRIVATE.0;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(34),
                    (&border as *const u32).cast::<c_void>(),
                    size_of::<u32>() as u32,
                );
            }
        }

        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let initial_w = scale_dpi(1200, dpi);
        let initial_h = scale_dpi(780, dpi);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                initial_w,
                initial_h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE,
            );
        }

        let app = Rc::new(Self {
            hwnd,
            is_private_window,
            shared_state,
            manager,
            environment: RefCell::new(None),
            tabs: RefCell::new(Vec::new()),
            active_index: Cell::new(0),
            next_tab_id: Cell::new(1),
            controls: RefCell::new(None),
            gdi: RefCell::new(GdiResources::new(dpi)),
            dpi: Cell::new(dpi),
            omnibox_rect: Cell::new(RECT::default()),
            omnibox_focused: Cell::new(false),
            hover_hit: Cell::new(TabHit::None),
            tracking_mouse: Cell::new(false),
            pending_new_windows: Rc::new(RefCell::new(VecDeque::new())),
            smoke_timer_active: Cell::new(false),
            destroyed: Cell::new(false),
            auto_sleep_secs: Cell::new(0),
            tab_last_activity: RefCell::new(Vec::new()),
            auto_sleep_timer_armed: Cell::new(false),
            ctx_menu_tab: Cell::new(None),
            zoom_popup_hwnd: RefCell::new(None),
            zoom_popup_percent: Cell::new(100),
            zoom_popup_silent_tab: Cell::new(None),
            zoom_popup_mouse_over: Cell::new(false),
            zoom_popup_hover: Cell::new(-1),
            zoom_popup_tracking: Cell::new(false),
            zoom_popup_last_interaction: Cell::new(Instant::now()),
        });

        let raw_ptr = Rc::into_raw(Rc::clone(&app)) as isize;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr);
        }

        app.create_child_controls(hinstance)?;
        app.apply_fonts();
        app.layout_chrome();
        Ok(app)
    }

    fn create_child_controls(&self, hinstance: HINSTANCE) -> Result<(), String> {
        let btn_class = wide_null("BUTTON");
        let edit_class = wide_null("EDIT");
        let base_btn_style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_OWNERDRAW as u32);

        let make_btn = |label: &str, id: u16| -> Result<HWND, String> {
            let text_w = wide_null(label);
            unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR::from_raw(btn_class.as_ptr()),
                    PCWSTR::from_raw(text_w.as_ptr()),
                    base_btn_style,
                    0,
                    0,
                    10,
                    10,
                    Some(self.hwnd),
                    Some(HMENU(id as usize as *mut c_void)),
                    Some(hinstance),
                    None,
                )
            }
            .map_err(|e| format!("Failed to create toolbar button '{label}': {}", e.message()))
        };

        let btn_back = make_btn("<", ID_BTN_BACK)?;
        let btn_forward = make_btn(">", ID_BTN_FORWARD)?;
        let btn_reload = make_btn("↻", ID_BTN_RELOAD)?;
        let btn_home = make_btn("⌂", ID_BTN_HOME)?;
        let btn_shield = make_btn("Shield", ID_BTN_SHIELD)?;
        let initial_engine = self
            .shared_state
            .read()
            .map(|g| g.config.search_engine_for(self.is_private_window))
            .unwrap_or_default();
        let btn_search = make_btn(search_engine_button_label(initial_engine), ID_BTN_SEARCH)?;
        let btn_private = make_btn("Private", ID_BTN_PRIVATE)?;
        let btn_menu = make_btn("Menu", ID_BTN_MENU)?;

        let empty_w = wide_null("");
        let omnibox = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR::from_raw(edit_class.as_ptr()),
                PCWSTR::from_raw(empty_w.as_ptr()),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | WINDOW_STYLE((ES_AUTOHSCROLL | ES_LEFT) as u32),
                0,
                0,
                100,
                24,
                Some(self.hwnd),
                Some(HMENU(ID_OMNIBOX as usize as *mut c_void)),
                Some(hinstance),
                None,
            )
        }
        .map_err(|e| format!("Failed to create omnibox control: {}", e.message()))?;

        let cue = wide_null("Search or enter URL");
        unsafe {
            let _ = SendMessageW(
                omnibox,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(cue.as_ptr() as isize)),
            );
            let _ = SendMessageW(
                omnibox,
                EM_SETMARGINS,
                Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)),
                Some(make_lparam_u16(6, 6)),
            );
            let _ = SetWindowSubclass(
                omnibox,
                Some(omnibox_subclass_proc),
                OMNIBOX_SUBCLASS_ID,
                self.hwnd.0 as usize,
            );
        }

        *self.controls.borrow_mut() = Some(Controls {
            btn_back,
            btn_forward,
            btn_reload,
            btn_home,
            omnibox,
            btn_shield,
            btn_private,
            btn_search,
            btn_menu,
        });
        Ok(())
    }

    fn apply_fonts(&self) {
        let gdi = self.gdi.borrow();
        if let Some(ctrl) = self.controls.borrow().as_ref() {
            let ui_lp = Some(LPARAM(1));
            unsafe {
                let _ = SendMessageW(
                    ctrl.btn_back,
                    WM_SETFONT,
                    Some(WPARAM(gdi.icon_font.0 as usize)),
                    ui_lp,
                );
                let _ = SendMessageW(
                    ctrl.btn_forward,
                    WM_SETFONT,
                    Some(WPARAM(gdi.icon_font.0 as usize)),
                    ui_lp,
                );
                let _ = SendMessageW(
                    ctrl.btn_reload,
                    WM_SETFONT,
                    Some(WPARAM(gdi.icon_font.0 as usize)),
                    ui_lp,
                );
                let _ = SendMessageW(
                    ctrl.btn_home,
                    WM_SETFONT,
                    Some(WPARAM(gdi.icon_font.0 as usize)),
                    ui_lp,
                );
                let _ = SendMessageW(
                    ctrl.omnibox,
                    WM_SETFONT,
                    Some(WPARAM(gdi.ui_font.0 as usize)),
                    ui_lp,
                );
                let _ = SendMessageW(
                    ctrl.btn_shield,
                    WM_SETFONT,
                    Some(WPARAM(gdi.tab_font.0 as usize)),
                    ui_lp,
                );
                let _ = SendMessageW(
                    ctrl.btn_private,
                    WM_SETFONT,
                    Some(WPARAM(gdi.tab_font.0 as usize)),
                    ui_lp,
                );
                let _ = SendMessageW(
                    ctrl.btn_search,
                    WM_SETFONT,
                    Some(WPARAM(gdi.tab_font.0 as usize)),
                    ui_lp,
                );
                let _ = SendMessageW(
                    ctrl.btn_menu,
                    WM_SETFONT,
                    Some(WPARAM(gdi.icon_font.0 as usize)),
                    ui_lp,
                );
            }
        }
    }

    pub fn set_environment(&self, env: ICoreWebView2Environment) {
        *self.environment.borrow_mut() = Some(env);
        // Load auto-sleep setting from shared config
        if let Ok(guard) = self.shared_state.read() {
            self.auto_sleep_secs.set(guard.config.auto_sleep_seconds);
        }
        self.arm_auto_sleep_timer();
    }

    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = UpdateWindow(self.hwnd);
        }
    }

    pub fn start_smoke_timer(&self, secs: u64) {
        let ms = secs.saturating_mul(1000).clamp(100, u32::MAX as u64) as u32;
        unsafe {
            let _ = SetTimer(Some(self.hwnd), SMOKE_TIMER_ID, ms, None);
        }
        self.smoke_timer_active.set(true);
    }

    fn content_rect(&self) -> RECT {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let dpi = self.dpi.get();
        let top = scale_dpi(BASE_TAB_STRIP_H + BASE_TOOLBAR_H, dpi);
        RECT {
            left: 0,
            top,
            right: rc.right.max(0),
            bottom: rc.bottom.max(top),
        }
    }

    fn layout_chrome(&self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let width = rc.right.max(0);
        let dpi = self.dpi.get();
        let strip_h = scale_dpi(BASE_TAB_STRIP_H, dpi);
        let toolbar_h = scale_dpi(BASE_TOOLBAR_H, dpi);
        let pad_x = scale_dpi(8, dpi);
        let gap = scale_dpi(4, dpi);
        let btn_w = scale_dpi(BASE_NAV_BTN_W, dpi);
        let btn_h = scale_dpi(BASE_OMNIBOX_H, dpi);
        let shield_w = scale_dpi(BASE_SHIELD_BTN_W, dpi);
        let priv_w = scale_dpi(BASE_PRIV_BTN_W, dpi);
        let search_w = scale_dpi(BASE_SEARCH_BTN_W, dpi);
        let menu_w = scale_dpi(BASE_MENU_BTN_W, dpi);
        let row_y = strip_h + (toolbar_h - btn_h) / 2;

        let mut x = pad_x;
        let right_block_w = search_w + gap + shield_w + gap + priv_w + gap + menu_w;
        let search_x = (width - pad_x - right_block_w)
            .max(x + btn_w * 4 + gap * 4 + scale_dpi(96, dpi));
        let shield_x = search_x + search_w + gap;
        let priv_x = shield_x + shield_w + gap;
        let menu_x = priv_x + priv_w + gap;
        let omni_x = x + btn_w * 4 + gap * 4 + scale_dpi(4, dpi);
        let omni_w = (search_x - omni_x - scale_dpi(6, dpi)).max(40);
        let omni_border_rect = RECT {
            left: omni_x,
            top: row_y,
            right: omni_x + omni_w,
            bottom: row_y + btn_h,
        };
        self.omnibox_rect.set(omni_border_rect);

        let ctrl = *self.controls.borrow();
        if let Some(ctrl) = ctrl {
            unsafe {
                let _ = MoveWindow(ctrl.btn_back, x, row_y, btn_w, btn_h, true);
                x += btn_w + gap;
                let _ = MoveWindow(ctrl.btn_forward, x, row_y, btn_w, btn_h, true);
                x += btn_w + gap;
                let _ = MoveWindow(ctrl.btn_reload, x, row_y, btn_w, btn_h, true);
                x += btn_w + gap;
                let _ = MoveWindow(ctrl.btn_home, x, row_y, btn_w, btn_h, true);

                // Inset EDIT slightly inside the painted rounded omnibox frame.
                let edit_h = scale_dpi(20, dpi);
                let edit_y = row_y + (btn_h - edit_h) / 2;
                let inset_x = scale_dpi(6, dpi);
                let _ = MoveWindow(
                    ctrl.omnibox,
                    omni_x + inset_x,
                    edit_y,
                    (omni_w - inset_x * 2).max(20),
                    edit_h,
                    true,
                );
                let _ = MoveWindow(ctrl.btn_search, search_x, row_y, search_w, btn_h, true);
                let _ = MoveWindow(ctrl.btn_shield, shield_x, row_y, shield_w, btn_h, true);
                let _ = MoveWindow(ctrl.btn_private, priv_x, row_y, priv_w, btn_h, true);
                let _ = MoveWindow(ctrl.btn_menu, menu_x, row_y, menu_w, btn_h, true);
            }
        }

        let content = self.content_rect();
        let active = self.tabs.borrow().get(self.active_index.get()).cloned();
        if let Some(tab) = active {
            tab.set_bounds(content);
        }
    }

    pub fn open_tab(&self, initial_url: &str, _is_private: bool) -> Result<(), String> {
        // Enforce strict window isolation: normal windows hold normal tabs, private windows hold private tabs.
        let effective_private = self.is_private_window;
        // Clone the environment handle without holding a RefCell borrow across wait_with_pump_w.
        let env = self
            .environment
            .borrow()
            .clone()
            .ok_or_else(|| "WebView2 environment is not initialized.".to_string())?;

        let tab_id = self.next_tab_id.get();
        self.next_tab_id.set(tab_id + 1);
        let bounds = self.content_rect();
        let pending = Rc::clone(&self.pending_new_windows);

        let new_tab = TabWebView::create(
            tab_id,
            self.hwnd,
            &env,
            initial_url,
            effective_private,
            bounds,
            pending,
            &self.shared_state,
        )?;

        if self.destroyed.get() {
            let mut doomed = new_tab;
            doomed.close();
            return Ok(());
        }

        self.hide_zoom_popup();
        let prev = self.tabs.borrow().get(self.active_index.get()).cloned();
        if let Some(prev) = prev {
            prev.set_visible(false);
        }

        let new_idx = {
            let mut tabs = self.tabs.borrow_mut();
            tabs.push(new_tab);
            tabs.len() - 1
        };
        // Initialize per-tab idle tracking
        self.tab_last_activity.borrow_mut().push(Instant::now());
        self.active_index.set(new_idx);

        let active = self.tabs.borrow().get(new_idx).cloned();
        if let Some(active) = active {
            active.set_bounds(self.content_rect());
            active.set_visible(true);
            active.focus();
        }
        self.sync_chrome(true);
        self.invalidate_chrome();
        self.arm_auto_sleep_timer();
        Ok(())
    }

    pub fn duplicate_tab(&self, idx: usize) -> Result<(), String> {
        let info = self
            .tabs
            .borrow()
            .get(idx)
            .map(|t| (t.url(), t.is_private));
        let Some((url, is_private)) = info else {
            return Ok(());
        };
        self.open_tab(&url, is_private)
    }

    pub fn cycle_tab(&self, forward: bool) {
        let len = self.tabs.borrow().len();
        if len <= 1 {
            return;
        }
        let next = crate::app_core::cycle_tab_index(self.active_index.get(), len, forward);
        self.switch_to_tab(next);
    }

    fn switch_to_tab(&self, idx: usize) {
        let old_idx = self.active_index.get();
        let (old, new_tab) = {
            let tabs = self.tabs.borrow();
            if idx >= tabs.len() {
                return;
            }
            (tabs.get(old_idx).cloned(), tabs.get(idx).cloned())
        };
        if idx == old_idx {
            self.note_tab_activity(idx);
            return;
        }
        self.hide_zoom_popup();
        if let Some(old) = old {
            old.set_visible(false);
        }
        self.active_index.set(idx);
        let bounds = self.content_rect();
        if let Some(new_tab) = new_tab {
            new_tab.set_bounds(bounds);
            new_tab.set_visible(true);
            new_tab.focus();
        }
        self.note_tab_activity(idx);
        self.sync_chrome(true);
        self.invalidate_chrome();
    }

    fn close_tab(&self, idx: usize) {
        self.hide_zoom_popup();
        let mut removed = {
            let mut tabs = self.tabs.borrow_mut();
            if idx >= tabs.len() {
                return;
            }
            tabs.remove(idx)
        };
        // Remove idle tracking for closed tab
        {
            let mut activities = self.tab_last_activity.borrow_mut();
            if idx < activities.len() {
                activities.remove(idx);
            }
        }
        removed.close();

        let remaining = self.tabs.borrow().len();
        if remaining == 0 {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            return;
        }

        let old_active = self.active_index.get();
        let next_active = if old_active >= remaining {
            remaining - 1
        } else if idx < old_active {
            old_active - 1
        } else {
            old_active
        };
        self.active_index.set(next_active);

        let bounds = self.content_rect();
        let active = self.tabs.borrow().get(next_active).cloned();
        if let Some(active) = active {
            active.set_bounds(bounds);
            active.set_visible(true);
            active.focus();
        }
        self.sync_chrome(true);
        self.invalidate_chrome();
    }

    /// Arm the auto-sleep Win32 timer if auto-sleep is enabled (> 0 seconds).
    fn arm_auto_sleep_timer(&self) {
        let secs = self.auto_sleep_secs.get();
        if secs == 0 {
            if self.auto_sleep_timer_armed.get() {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), AUTO_SLEEP_TIMER_ID);
                }
                self.auto_sleep_timer_armed.set(false);
            }
            return;
        }
        if !self.auto_sleep_timer_armed.get() {
            unsafe {
                let _ = SetTimer(
                    Some(self.hwnd),
                    AUTO_SLEEP_TIMER_ID,
                    1000, // fire every second
                    None,
                );
            }
            self.auto_sleep_timer_armed.set(true);
        }
    }

    /// Check each non-active tab: if idle longer than auto_sleep_seconds, sleep it.
    fn check_auto_sleep(&self) {
        let secs = self.auto_sleep_secs.get();
        if secs == 0 {
            return;
        }
        let active = self.active_index.get();
        let now = Instant::now();
        let sleep_candidates: Vec<usize> = {
            let tabs = self.tabs.borrow();
            let activities = self.tab_last_activity.borrow();
            tabs.iter()
                .enumerate()
                .filter(|(i, t)| *i != active && !t.is_sleeping.get())
                .filter(|(i, t)| {
                    activities.get(*i).map_or(true, |a| now.duration_since(*a).as_secs() >= secs)
                })
                .map(|(i, _)| i)
                .collect()
        };
        let has_candidates = !sleep_candidates.is_empty();
        // Sleep from highest index to lowest to avoid invalidating indices
        for idx in sleep_candidates.into_iter().rev() {
            if let Some(tab) = self.tabs.borrow().get(idx).cloned() {
                tab.sleep();
            }
        }
        if has_candidates {
            self.sync_chrome(true);
            self.invalidate_chrome();
        }
    }

    /// Record user activity for a tab (resets its idle timer).
    fn note_tab_activity(&self, idx: usize) {
        let mut activities = self.tab_last_activity.borrow_mut();
        if idx < activities.len() {
            activities[idx] = Instant::now();
        }
    }

    /// Sleep the active tab: destroy its WebView2 controller, keep URL/title/private flag.
    /// Never sleeps the active tab — callers must ensure idx != active_index.
    fn sleep_tab(&self) {
        let active = self.active_index.get();
        let tabs_len = self.tabs.borrow().len();
        if tabs_len <= 1 {
            return; // never sleep the only/active tab
        }
        let mut sleep_idx = None;
        {
            let tabs = self.tabs.borrow();
            for (i, t) in tabs.iter().enumerate() {
                if i != active && !t.is_sleeping.get() {
                    sleep_idx = Some(i);
                    break;
                }
            }
        }
        if let Some(idx) = sleep_idx {
            let tab = self.tabs.borrow().get(idx).cloned();
            if let Some(tab) = tab {
                tab.sleep();
                // Placeholder shown via WM_PAINT / content area; sync chrome to reflect state
                self.sync_chrome(true);
                self.invalidate_chrome();
            }
        }
    }

    /// Sleep a specific tab at the given index (must not be the active tab).
    fn sleep_tab_at(&self, idx: usize) {
        let active = self.active_index.get();
        if idx == active {
            return; // never sleep the active tab
        }
        let tab = self.tabs.borrow().get(idx).cloned();
        if let Some(tab) = tab {
            if tab.is_sleeping.get() {
                return;
            }
            tab.sleep();
            self.sync_chrome(true);
            self.invalidate_chrome();
        }
    }

    /// Sleep all non-active tabs.
    fn sleep_all_tabs(&self) {
        let active = self.active_index.get();
        let sleeping: Vec<usize> = {
            let tabs = self.tabs.borrow();
            tabs.iter()
                .enumerate()
                .filter(|(i, t)| *i != active && !t.is_sleeping.get())
                .map(|(i, _)| i)
                .collect()
        };
        // Sleep from highest index to lowest to avoid invalidating indices
        for idx in sleeping.into_iter().rev() {
            if let Some(tab) = self.tabs.borrow().get(idx).cloned() {
                tab.sleep();
            }
        }
        self.sync_chrome(true);
        self.invalidate_chrome();
    }

    /// Wake a sleeping tab at the given index: recreate its WebView2 controller and restore URL.
    fn wake_tab(&self, idx: usize) {
        let tab_opt = {
            let tabs = self.tabs.borrow();
            tabs.get(idx).cloned()
        };
        let Some(tab) = tab_opt else {
            return;
        };
        if !tab.is_sleeping.get() {
            return;
        }
        self.hide_zoom_popup();
        let url = tab.meta.borrow().url.clone();
        let is_private = tab.is_private;
        let tab_id = tab.id;
        let saved_zoom = tab.meta.borrow().zoom_factor;
        if (saved_zoom - 1.0).abs() > 0.01 {
            self.zoom_popup_silent_tab.set(Some(tab_id));
        }

        // Remove the sleeping tab and create a fresh one at the same position
        let mut removed = None;
        {
            let mut tabs = self.tabs.borrow_mut();
            if idx < tabs.len() {
                removed = Some(tabs.remove(idx));
            }
        }
        drop(removed);

        let env = self.environment.borrow();
        let env = match env.as_ref() {
            Some(e) => e,
            None => return,
        };
        let bounds = self.content_rect();
        match TabWebView::create(
            tab_id,
            self.hwnd,
            env,
            &url,
            is_private,
            bounds,
            Rc::clone(&self.pending_new_windows),
            &self.shared_state,
        ) {
            Ok(new_tab) => {
                {
                    let mut tabs = self.tabs.borrow_mut();
                    tabs.insert(idx, new_tab.clone());
                }
                // Restore saved zoom factor so it survives sleep/wake.
                let _ = new_tab.set_zoom_factor(saved_zoom);
                // Update idle tracking for the woken tab
                {
                    let mut activities = self.tab_last_activity.borrow_mut();
                    if idx < activities.len() {
                        activities[idx] = Instant::now();
                    }
                }
                self.active_index.set(idx);
                self.sync_chrome(true);
                self.invalidate_chrome();
            }
            Err(err) => {
                self.zoom_popup_silent_tab.set(None);
                show_message_box(
                    Some(self.hwnd),
                    "Failed to Wake Tab",
                    &err,
                    true,
                );
            }
        }
    }

    fn active_is_private(&self) -> bool {
        self.is_private_window
            || self
                .tabs
                .borrow()
                .get(self.active_index.get())
                .map(|t| t.is_private)
                .unwrap_or(false)
    }

    fn open_private_window(&self) {
        if let Some(mgr) = self.manager.upgrade() {
            if let Err(err) = mgr.open_window(true, "shield://home") {
                show_message_box(Some(self.hwnd), "Failed to Open Private Window", &err, true);
            }
        }
    }

    fn sync_chrome(&self, force_omnibox: bool) {
        let info = self.tabs.borrow().get(self.active_index.get()).map(|t| {
            (
                t.id,
                t.url(),
                t.title(),
                t.is_private,
                t.can_go_back(),
                t.can_go_forward(),
            )
        });

        let Some((tab_id, url, title, is_private, can_back, can_fwd)) = info else {
            return;
        };
        let blocked_on_tab = self
            .shared_state
            .read()
            .map(|g| g.blocked_count_for_page(tab_id))
            .unwrap_or(0);

        let win_title = if is_private {
            if title.is_empty() {
                "Private — ShieldSurf".to_string()
            } else {
                format!("{title} — Private — ShieldSurf")
            }
        } else if title.is_empty() {
            "ShieldSurf".to_string()
        } else {
            format!("{title} — ShieldSurf")
        };
        let win_title_w = wide_null(&win_title);
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR::from_raw(win_title_w.as_ptr()));
        }

        let ctrl = *self.controls.borrow();
        if let Some(ctrl) = ctrl {
            let shield_label = if blocked_on_tab > 0 {
                format!("Shield ({blocked_on_tab})")
            } else {
                "Shield".to_string()
            };
            let shield_w = wide_null(&shield_label);
            let engine_label = self
                .shared_state
                .read()
                .map(|g| search_engine_button_label(g.config.search_engine_for(is_private)))
                .unwrap_or("Brave");
            let search_w = wide_null(engine_label);
            unsafe {
                let _ = SetWindowTextW(ctrl.btn_shield, PCWSTR::from_raw(shield_w.as_ptr()));
                let _ = SetWindowTextW(ctrl.btn_search, PCWSTR::from_raw(search_w.as_ptr()));
                let _ = EnableWindow(ctrl.btn_back, can_back);
                let _ = EnableWindow(ctrl.btn_forward, can_fwd);
                let _ = InvalidateRect(Some(ctrl.btn_back), None, false);
                let _ = InvalidateRect(Some(ctrl.btn_forward), None, false);
                let _ = InvalidateRect(Some(ctrl.btn_shield), None, false);
                let _ = InvalidateRect(Some(ctrl.btn_private), None, false);
                let _ = InvalidateRect(Some(ctrl.btn_search), None, false);
                let _ = InvalidateRect(Some(ctrl.btn_menu), None, false);
            }

            let should_update_text = force_omnibox || !self.omnibox_focused.get();
            if should_update_text {
                let url_w = wide_null(&url);
                unsafe {
                    let _ = SetWindowTextW(ctrl.omnibox, PCWSTR::from_raw(url_w.as_ptr()));
                }
            }
        }
        self.invalidate_chrome();
    }

    fn invalidate_chrome(&self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let chrome_rect = RECT {
            left: 0,
            top: 0,
            right: rc.right,
            bottom: scale_dpi(BASE_TAB_STRIP_H + BASE_TOOLBAR_H, self.dpi.get()),
        };
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), Some(&chrome_rect), false);
        }
    }

    fn focus_omnibox(&self) {
        let ctrl = *self.controls.borrow();
        if let Some(ctrl) = ctrl {
            unsafe {
                let _ = SetFocus(Some(ctrl.omnibox));
                let _ = SendMessageW(
                    ctrl.omnibox,
                    EM_SETSEL,
                    Some(WPARAM(0)),
                    Some(LPARAM(-1isize)),
                );
            }
        }
    }

    fn restore_omnibox_from_active_tab(&self) {
        let url = self
            .tabs
            .borrow()
            .get(self.active_index.get())
            .map(|t| t.url())
            .unwrap_or_default();
        let ctrl = *self.controls.borrow();
        if let Some(ctrl) = ctrl {
            let url_w = wide_null(&url);
            unsafe {
                let _ = SetWindowTextW(ctrl.omnibox, PCWSTR::from_raw(url_w.as_ptr()));
            }
        }
        let active = self.tabs.borrow().get(self.active_index.get()).cloned();
        if let Some(tab) = active {
            tab.focus();
        }
    }

    fn submit_omnibox(&self) {
        let ctrl = *self.controls.borrow();
        let text = if let Some(ctrl) = ctrl {
            read_window_text(ctrl.omnibox)
        } else {
            return;
        };
        let is_private = self.active_is_private();
        let engine = self
            .shared_state
            .read()
            .map(|g| g.config.search_engine_for(is_private))
            .unwrap_or_default();
        let resolved = crate::privacy::resolve_omnibox_input(&text, engine);

        let active = self.tabs.borrow().get(self.active_index.get()).cloned();
        if let Some(tab) = active {
            tab.navigate(&resolved, &self.shared_state);
            tab.focus();
        }
        self.sync_chrome(true);
    }

    fn handle_shortcut(&self, action: ShortcutAction) {
        match action {
            ShortcutAction::NewTab => {
                if let Err(err) = self.open_tab("shield://home", self.is_private_window) {
                    show_message_box(Some(self.hwnd), "Failed to Open Tab", &err, true);
                }
            }
            ShortcutAction::NewPrivateTab => {
                self.open_private_window();
            }
            ShortcutAction::CloseTab => {
                self.close_tab(self.active_index.get());
            }
            ShortcutAction::FocusOmnibox => {
                self.focus_omnibox();
            }
            ShortcutAction::Reload => {
                let active = self.tabs.borrow().get(self.active_index.get()).cloned();
                if let Some(tab) = active {
                    tab.reload(&self.shared_state);
                }
            }
            ShortcutAction::NextTab => {
                self.cycle_tab(true);
            }
            ShortcutAction::PrevTab => {
                self.cycle_tab(false);
            }
            ShortcutAction::FindInPage => {
                if let (Some(tab), Some(env)) = (
                    self.tabs.borrow().get(self.active_index.get()).cloned(),
                    self.environment.borrow().clone(),
                ) {
                    if let Err(err) = tab.start_find(&env) {
                        show_message_box(Some(self.hwnd), "Find in Page", &err, true);
                    }
                }
            }
            ShortcutAction::ZoomIn | ShortcutAction::ZoomOut | ShortcutAction::ZoomReset => {
                self.zoom_popup_silent_tab.set(None);
                let idx = self.active_index.get();
                if let Some(tab) = self.tabs.borrow().get(idx).cloned() {
                    if let Ok(factor) = tab.adjust_zoom(action) {
                        self.note_tab_activity(idx);
                        self.show_zoom_popup((factor * 100.0).round() as i32);
                    }
                }
            }
            ShortcutAction::DevTools => {
                if let Some(tab) = self.tabs.borrow().get(self.active_index.get()).cloned() {
                    if let Err(err) = tab.open_dev_tools() {
                        show_message_box(Some(self.hwnd), "Developer Tools", &err, true);
                    }
                }
            }
            ShortcutAction::SleepTab => {
                self.sleep_tab();
            }
            ShortcutAction::SleepAllTabs => {
                self.sleep_all_tabs();
            }
        }
    }

    fn drain_pending_new_windows(&self) {
        let items: Vec<(String, bool)> = self.pending_new_windows.borrow_mut().drain(..).collect();
        for (url, _is_private) in items {
            if let Err(err) = self.open_tab(&url, self.is_private_window) {
                show_message_box(Some(self.hwnd), "Failed to Open Link in Tab", &err, true);
            }
        }
    }

    fn open_shield_dialog(&self) {
        let active = self.tabs.borrow().get(self.active_index.get()).cloned();
        let Some(tab) = active else {
            return;
        };
        let host = crate::privacy::extract_host(&tab.url());
        let out = crate::win::dialogs::show_shield_dialog(
            self.hwnd,
            tab.id,
            host,
            Arc::clone(&self.shared_state),
        );
        if out.start_picker {
            tab.start_element_picker();
            tab.focus();
        } else if out.open_filter_lists {
            let changed =
                crate::win::dialogs::show_filter_lists_dialog(self.hwnd, Arc::clone(&self.shared_state));
            if changed {
                tab.reapply_cosmetics(&self.shared_state);
                tab.reload(&self.shared_state);
            }
        } else if out.reload_tab {
            tab.reapply_cosmetics(&self.shared_state);
            tab.reload(&self.shared_state);
        }
        self.sync_chrome(false);
    }

    fn open_search_engine_dialog(&self) {
        crate::win::dialogs::show_search_engine_dialog(
            self.hwnd,
            Arc::clone(&self.shared_state),
        );
        self.sync_chrome(false);
    }

    fn open_settings_menu(&self) {
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };
        let items: &[(u16, &str)] = &[
            (ID_MENU_NEW_TAB, "New Tab\tCtrl+T"),
            (ID_MENU_NEW_PRIVATE, "New Private Window\tCtrl+Shift+N"),
            (ID_MENU_SEARCH_ENGINE, "Search Engine (Brave / DuckDuckGo)..."),
            (ID_MENU_SHIELDS, "Shields for This Site..."),
            (ID_MENU_FILTER_LISTS, "Filter Lists & Custom Rules..."),
            (0, ""),
            (ID_MENU_FIND, "Find in Page\tCtrl+F"),
            (ID_MENU_ZOOM_IN, "Zoom In\tCtrl++"),
            (ID_MENU_ZOOM_OUT, "Zoom Out\tCtrl+-"),
            (ID_MENU_ZOOM_RESET, "Reset Zoom\tCtrl+0"),
            (ID_MENU_DEVTOOLS, "Developer Tools\tF12"),
            (ID_MENU_SLEEP, "Sleep Tab\tCtrl+Shift+S"),
            (ID_MENU_SLEEP_ALL, "Sleep All Tabs\tCtrl+Shift+A"),
        ];
        for (id, label) in items {
            let text = wide_null(label);
            unsafe {
                if *id == 0 {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                } else {
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        *id as usize,
                        PCWSTR::from_raw(text.as_ptr()),
                    );
                }
            }
        }
        let mut pt = POINT::default();
        let chosen = if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            unsafe {
                TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
                    pt.x,
                    pt.y,
                    None,
                    self.hwnd,
                    None,
                )
                .0
            }
        } else {
            0
        };
        unsafe {
            let _ = DestroyMenu(menu);
        }
        if chosen > 0 {
            self.handle_menu_command(chosen as u16);
        }
    }

    fn handle_menu_command(&self, id: u16) {
        match id {
            ID_MENU_NEW_TAB => {
                if let Err(err) = self.open_tab("shield://home", self.is_private_window) {
                    show_message_box(Some(self.hwnd), "Failed to Open Tab", &err, true);
                }
            }
            ID_MENU_NEW_PRIVATE => self.open_private_window(),
            ID_MENU_SEARCH_ENGINE => self.open_search_engine_dialog(),
            ID_MENU_SHIELDS => self.open_shield_dialog(),
            ID_MENU_FILTER_LISTS => {
                let changed = crate::win::dialogs::show_filter_lists_dialog(
                    self.hwnd,
                    Arc::clone(&self.shared_state),
                );
                if changed {
                    if let Some(tab) = self.tabs.borrow().get(self.active_index.get()).cloned() {
                        tab.reapply_cosmetics(&self.shared_state);
                        tab.reload(&self.shared_state);
                    }
                }
                self.sync_chrome(false);
            }
            ID_MENU_FIND => self.handle_shortcut(ShortcutAction::FindInPage),
            ID_MENU_ZOOM_IN => self.handle_shortcut(ShortcutAction::ZoomIn),
            ID_MENU_ZOOM_OUT => self.handle_shortcut(ShortcutAction::ZoomOut),
            ID_MENU_ZOOM_RESET => self.handle_shortcut(ShortcutAction::ZoomReset),
            ID_MENU_DEVTOOLS => self.handle_shortcut(ShortcutAction::DevTools),
            ID_MENU_SLEEP => {
                self.sleep_tab();
            }
            ID_MENU_SLEEP_ALL => {
                self.sleep_all_tabs();
            }
            _ => {}
        }
    }

    fn emit_smoke_result_and_exit(&self) {
        if self.smoke_timer_active.replace(false) {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), SMOKE_TIMER_ID);
            }
        }

        let fail = |reason: &str| -> ! {
            eprintln!("SMOKE_FAIL: {reason}");
            std::process::exit(1);
        };

        let pump_wait = |ms: u64| {
            let start = std::time::Instant::now();
            let mut msg = MSG::default();
            while start.elapsed().as_millis() < ms as u128 {
                unsafe {
                    while windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                        &mut msg,
                        None,
                        0,
                        0,
                        windows::Win32::UI::WindowsAndMessaging::PM_REMOVE,
                    )
                    .as_bool()
                    {
                        let _ = TranslateMessage(&msg);
                        let _ = DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        };

        // Verification-only hooks are compiled ONLY into debug builds and require an
        // isolated SHIELDSURF_DATA_DIR, so they can never touch the real profile/config.
        #[cfg(debug_assertions)]
        {
            if let Some(mode) = isolated_verify_mode("SHIELDSURF_VERIFY_PHASE2") {
                self.run_phase2_verification(&mode);
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
                return;
            }
            if let Some(mode) = isolated_verify_mode("SHIELDSURF_VERIFY_PHASE3") {
                self.run_phase3_verification(&mode);
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
                return;
            }
        }

        // Start a local HTTP test server for real-page adblock, target="_blank", and cookie/storage tests.
        let listener = match std::net::TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(e) => fail(&format!("failed to bind local smoke test server: {e}")),
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let _ = listener.set_nonblocking(false);
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for stream in listener.incoming().flatten() {
                let mut s = stream;
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let body = if path.starts_with("/child") {
                    "<!doctype html><html><head><title>ChildPage</title></head><body><h1>Child</h1></body></html>"
                } else {
                    "<!doctype html><html><head><title>AdTest</title>\
                     <script src=\"https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js\"></script>\
                     <script src=\"https://static.ads-twitter.com/uwt.js\"></script>\
                     </head><body>\
                     <ins id=\"adbox\" class=\"adsbygoogle\" style=\"display:block\">AdBanner</ins>\
                     <div id=\"procbox\">Sponsored Content</div>\
                     <a id=\"blankLink\" href=\"/child\" target=\"_blank\">Open Child</a>\
                     </body></html>"
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        let base_url = format!("http://127.0.0.1:{port}");

        // 1. Exercise multi-tab creation in normal window, Ctrl+Tab / Ctrl+Shift+Tab wrapping, and middle-tab close.
        if let Err(e) = self.open_tab("shield://home", false) {
            fail(&format!("open normal tab failed: {e}"));
        }
        if let Err(e) = self.open_tab(&format!("{base_url}/"), false) {
            fail(&format!("open local ad test page failed: {e}"));
        }
        pump_wait(900);

        // Verify network blocking fired (blocked > 0) and cosmetic hiding applied!
        let blocked_after_load = self
            .shared_state
            .read()
            .map(|g| g.total_blocked.load(Ordering::Relaxed))
            .unwrap_or(0);
        if blocked_after_load == 0 {
            fail("expected blocked > 0 on local ad test page");
        }
        let adbox_disp = self
            .tabs
            .borrow()
            .get(self.active_index.get())
            .and_then(|t| {
                t.eval_script_sync(
                    "getComputedStyle(document.getElementById('adbox')).display + '|' + (document.getElementById('shieldsurf-cosmetic-style') ? 'has_style' : 'no_style')"
                ).ok()
            })
            .unwrap_or_default();
        if !adbox_disp.contains("none") {
            fail(&format!("expected cosmetic hiding display:none on .adsbygoogle, got {adbox_disp}"));
        }

        // Verify target="_blank" in normal window stays in normal window as normal tab.
        let norm_tabs_before = self.tabs.borrow().len();
        let active_norm = self.tabs.borrow().get(self.active_index.get()).cloned();
        if let Some(t) = active_norm {
            let _ = t.eval_script_sync("document.getElementById('blankLink').click()");
        }
        pump_wait(600);
        self.drain_pending_new_windows();
        pump_wait(300);
        if self.tabs.borrow().len() != norm_tabs_before + 1 {
            fail("target=\"_blank\" did not open a new tab in normal window");
        }
        if self.tabs.borrow().iter().any(|t| t.is_private) {
            fail("normal window contained a private tab after target=\"_blank\"");
        }

        // Wrap test with Ctrl+Tab / Ctrl+Shift+Tab
        let norm_len = self.tabs.borrow().len();
        self.handle_shortcut(ShortcutAction::NextTab);
        if self.active_index.get() != 0 {
            fail(&format!("Ctrl+Tab wrap failed: expected 0, got {}", self.active_index.get()));
        }
        self.handle_shortcut(ShortcutAction::PrevTab);
        if self.active_index.get() != norm_len - 1 {
            fail(&format!("Ctrl+Shift+Tab wrap failed: expected {}, got {}", norm_len - 1, self.active_index.get()));
        }

        // 2. Exercise private windows (single shared engine, target="_blank" stays private, cookie/storage isolation).
        let Some(mgr) = self.manager.upgrade() else {
            fail("WindowManager unavailable during smoke test");
        };
        let priv1 = match mgr.open_window(true, &format!("{base_url}/")) {
            Ok(w) => w,
            Err(e) => fail(&format!("open 1st private window failed: {e}")),
        };
        // Prove single shared adblock::Engine across normal and private windows
        if !Arc::ptr_eq(&self.shared_state, &priv1.shared_state) {
            fail("normal and private windows do not share the same SharedShieldState/Engine");
        }
        pump_wait(800);

        // Set private cookie + localStorage in priv1
        let ptab_opt = priv1.tabs.borrow().first().cloned();
        if let Some(ptab) = ptab_opt {
            let _ = ptab.eval_script_sync(
                "document.cookie='priv_secret=yes; path=/'; localStorage.setItem('priv_key','yes');",
            );
            let _ = ptab.eval_script_sync("document.getElementById('blankLink').click()");
        }
        pump_wait(600);
        priv1.drain_pending_new_windows();
        pump_wait(300);
        if priv1.tabs.borrow().len() != 2 || priv1.tabs.borrow().iter().any(|t| !t.is_private) {
            fail("target=\"_blank\" in private window failed to stay in private window as private tab");
        }

        // Normal window must NOT see private cookie or localStorage
        let ntab_opt = self.tabs.borrow().get(2).cloned();
        if let Some(ntab) = ntab_opt {
            let norm_leak = ntab
                .eval_script_sync("document.cookie + '|' + (localStorage.getItem('priv_key')||'')")
                .unwrap_or_default();
            if norm_leak.contains("priv_secret") || norm_leak.contains("yes") {
                fail(&format!("normal window saw private cookie/storage: {norm_leak}"));
            }
        }

        let priv2 = match mgr.open_window(true, "shield://home") {
            Ok(w) => w,
            Err(e) => fail(&format!("open 2nd private window failed: {e}")),
        };
        if mgr.window_count() != 3 || mgr.private_window_count() != 2 {
            fail("unexpected multi-window count");
        }

        // Measure memory while normal + 2 private windows are live.
        let mut extra_pids: Vec<u32> = self
            .tabs
            .borrow()
            .iter()
            .filter_map(|t| t.browser_process_id)
            .collect();
        for t in priv1.tabs.borrow().iter().chain(priv2.tabs.borrow().iter()) {
            if let Some(p) = t.browser_process_id {
                extra_pids.push(p);
            }
        }
        let mem = crate::memory::measure_browser_memory_with_pids(&extra_pids);
        let metric = crate::memory::metric_label();

        // Close ALL private windows -> InPrivate session cleared!
        unsafe {
            let _ = DestroyWindow(priv2.hwnd);
            let _ = DestroyWindow(priv1.hwnd);
        }
        pump_wait(300);
        if mgr.window_count() != 1 || mgr.private_window_count() != 0 {
            fail("normal window did not survive closing all private windows");
        }

        // Open a fresh private window on the same origin and verify private cookies/storage are gone!
        let priv_fresh = match mgr.open_window(true, &format!("{base_url}/")) {
            Ok(w) => w,
            Err(e) => fail(&format!("open fresh private window failed: {e}")),
        };
        pump_wait(700);
        let ftab_opt = priv_fresh.tabs.borrow().first().cloned();
        if let Some(ftab) = ftab_opt {
            let leftover = ftab
                .eval_script_sync("document.cookie + '|' + (localStorage.getItem('priv_key')||'')")
                .unwrap_or_default();
            if leftover.contains("priv_secret") || leftover.contains("yes") {
                fail(&format!("private cookies/storage survived closing last private window: {leftover}"));
            }
        }
        unsafe {
            let _ = DestroyWindow(priv_fresh.hwnd);
        }

        while self.tabs.borrow().len() > 1 {
            let last = self.tabs.borrow().len() - 1;
            self.close_tab(last);
        }

        let (blocked, rules) = match self.shared_state.read() {
            Ok(guard) => (
                guard.total_blocked.load(Ordering::Relaxed),
                guard.engine.active_rules_count,
            ),
            Err(_) => (0, 0),
        };
        let (pid, url, title) = self
            .tabs
            .borrow()
            .get(self.active_index.get())
            .map(|t| {
                (
                    t.browser_process_id.unwrap_or(0),
                    t.url(),
                    t.title().replace(['\r', '\n'], " "),
                )
            })
            .unwrap_or_else(|| (0, String::new(), String::new()));

        println!(
            "SMOKE_RESULT metric=\"{metric}\" total_mb={:.1} main_mb={:.1} webview_mb={:.1} webview_procs={} blocked={blocked} rules={rules} webview2_pid={pid} url={url} title={title} shared_engine=true target_blank_verified=true private_cleanup_verified=true",
            mem.total_mb(),
            mem.main_mb(),
            mem.webkit_mb(),
            mem.webkit_proc_count
        );
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    #[cfg(debug_assertions)]
    fn run_phase2_verification(&self, mode: &str) {
        use std::sync::atomic::AtomicBool;
        let fail = |reason: &str| -> ! {
            eprintln!("VERIFY_P2_FAIL: {reason}");
            std::process::exit(1);
        };
        let pump_wait = |ms: u64| {
            let start = std::time::Instant::now();
            let mut msg = MSG::default();
            while start.elapsed().as_millis() < ms as u128 {
                unsafe {
                    while windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                        &mut msg,
                        None,
                        0,
                        0,
                        windows::Win32::UI::WindowsAndMessaging::PM_REMOVE,
                    )
                    .as_bool()
                    {
                        let _ = TranslateMessage(&msg);
                        let _ = DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        };

        let ws_hit_server = Arc::new(AtomicBool::new(false));
        let ws_flag = Arc::clone(&ws_hit_server);
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap_or_else(|e| fail(&format!("bind failed: {e}")));
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for stream in listener.incoming().flatten() {
                let mut s = stream;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                if req.to_ascii_lowercase().contains("upgrade: websocket") || path.starts_with("/ws") {
                    ws_flag.store(true, Ordering::Relaxed);
                    let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let (ct, body) = if path.ends_with(".js") {
                    ("application/javascript", "window.__tpLoaded = true;".to_string())
                } else if path.ends_with(".woff2") {
                    ("font/woff2", "wOF2_dummy".to_string())
                } else if path.starts_with("/mm") {
                    (
                        "text/html; charset=utf-8",
                        format!(
                            "<!doctype html><html><head>\
                             <style>@font-face{{font-family:'TF';src:url('http://localhost:{port}/test.woff2');}}body{{font-family:'TF';}}</style>\
                             <script src='http://localhost:{port}/thirdparty.js'></script>\
                             </head><body>MM</body></html>"
                        ),
                    )
                } else if path.starts_with("/proc") {
                    (
                        "text/html; charset=utf-8",
                        "<!doctype html><html><body style='margin:0'>\
                         <div id='pickme' style='position:fixed;left:10px;top:10px;width:80px;height:40px;background:#333'>PickMe</div>\
                         <div id='privpick' style='position:fixed;left:10px;top:80px;width:80px;height:40px;background:#444'>PrivPick</div>\
                         <div class='custom-rule-target'>CustomRule</div>\
                         <div id='upward_parent'><span>HideMe</span></div>\
                         <div id='stylebox'>Styled</div>\
                         <div id='removebox'>Removed</div>\
                         <ins id='adbox' class='adsbygoogle' style='display:block'>Ad</ins>\
                         <script src='https://static.ads-twitter.com/uwt.js'></script>\
                         </body></html>".to_string(),
                    )
                } else {
                    ("text/html; charset=utf-8", "<html><body>OK</body></html>".to_string())
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });

        let base = format!("http://127.0.0.1:{port}");
        let tab = self.tabs.borrow().first().cloned().unwrap_or_else(|| fail("no initial tab"));

        if mode == "2" {
            // Post-restart verification: check persisted engine rules, element picker rule, custom rule, and downloaded lists!
            let rules_on_restart = self.shared_state.read().map(|g| g.engine.active_rules_count).unwrap_or(0);
            tab.navigate(&format!("{base}/proc"), &self.shared_state);
            pump_wait(900);
            let pick_disp = tab
                .eval_script_sync("getComputedStyle(document.getElementById('pickme')).display")
                .unwrap_or_default();
            let custom_disp = tab
                .eval_script_sync("getComputedStyle(document.querySelector('.custom-rule-target')).display")
                .unwrap_or_default();
            let priv_disp = tab
                .eval_script_sync("getComputedStyle(document.getElementById('privpick')).display")
                .unwrap_or_default();
            if !pick_disp.contains("none") {
                fail(&format!("picker rule did not survive restart: {pick_disp}"));
            }
            if !custom_disp.contains("none") {
                fail(&format!("custom rule did not survive restart: {custom_disp}"));
            }
            if priv_disp.contains("none") {
                fail("private picker rule leaked across restart!");
            }
            println!(
                "VERIFY_P2_RESTART rules_on_restart={rules_on_restart} pick_disp={pick_disp} custom_disp={custom_disp} priv_disp={priv_disp}"
            );
            return;
        }

        // Mode 1:
        // (1) Element Picker in normal window + private window non-persistence
        tab.navigate(&format!("{base}/proc"), &self.shared_state);
        pump_wait(800);
        tab.start_element_picker();
        pump_wait(150);
        let _ = tab.eval_script_sync(
            "(()=>{document.dispatchEvent(new MouseEvent('mousemove',{bubbles:true,clientX:30,clientY:30}));document.dispatchEvent(new MouseEvent('click',{bubbles:true,cancelable:true,clientX:30,clientY:30}));})()",
        );
        pump_wait(400);
        let pick_after_click = tab
            .eval_script_sync("getComputedStyle(document.getElementById('pickme')).display")
            .unwrap_or_default();
        if !pick_after_click.contains("none") {
            fail(&format!("element picker did not hide #pickme: {pick_after_click}"));
        }
        tab.reload(&self.shared_state);
        pump_wait(700);
        let pick_after_reload = tab
            .eval_script_sync("getComputedStyle(document.getElementById('pickme')).display")
            .unwrap_or_default();
        if !pick_after_reload.contains("none") {
            fail(&format!("element picker rule did not persist after reload: {pick_after_reload}"));
        }

        // Private window picker: must hide in-memory, must NOT write to config.json on disk
        let mgr = self.manager.upgrade().unwrap();
        let priv_win = mgr.open_window(true, &format!("{base}/proc")).unwrap_or_else(|e| fail(&e));
        pump_wait(800);
        let ptab = priv_win.tabs.borrow().first().cloned().unwrap();
        ptab.start_element_picker();
        pump_wait(150);
        let _ = ptab.eval_script_sync(
            "(()=>{document.dispatchEvent(new MouseEvent('mousemove',{bubbles:true,clientX:30,clientY:95}));document.dispatchEvent(new MouseEvent('click',{bubbles:true,cancelable:true,clientX:30,clientY:95}));})()",
        );
        pump_wait(400);
        let priv_pick_disp = ptab
            .eval_script_sync("getComputedStyle(document.getElementById('privpick')).display")
            .unwrap_or_default();
        let cfg_disk = std::fs::read_to_string(crate::config::BrowserConfig::config_path()).unwrap_or_default();
        if cfg_disk.contains("privpick") {
            fail("private window element picker rule leaked into config.json on disk!");
        }
        unsafe { let _ = DestroyWindow(priv_win.hwnd); }
        pump_wait(200);
        println!("VERIFY_P2_PICKER normal_reload={pick_after_reload} private_in_mem={priv_pick_disp} leaked_to_disk=false");

        // (2) Medium Mode & Block Remote Fonts toggle ON -> verify logged, then OFF -> verify allowed
        if let Ok(mut w) = self.shared_state.write() {
            w.config.block_third_party_scripts = true;
            w.config.block_remote_fonts = true;
        }
        tab.navigate(&format!("{base}/mm"), &self.shared_state);
        pump_wait(800);
        let mm_blocked = self.shared_state.read().map(|g| g.blocked_for_page(tab.id)).unwrap_or_default();
        let has_3p_script = mm_blocked.recent_blocked.iter().any(|b| b.filter.contains("3p-script"));
        let has_remote_font = mm_blocked.recent_blocked.iter().any(|b| b.filter.contains("block-remote-font"));
        if !has_3p_script || !has_remote_font {
            fail(&format!("Medium Mode / Remote Font not logged: {:?}", mm_blocked.recent_blocked));
        }
        if let Ok(mut w) = self.shared_state.write() {
            w.config.block_third_party_scripts = false;
            w.config.block_remote_fonts = false;
        }
        tab.navigate(&format!("{base}/mm"), &self.shared_state);
        pump_wait(700);
        let mm_off = self.shared_state.read().map(|g| g.blocked_for_page(tab.id)).unwrap_or_default();
        if mm_off.blocked_count != 0 {
            fail(&format!("expected 0 blocked after toggling MM & Remote Fonts OFF, got {}", mm_off.blocked_count));
        }
        println!("VERIFY_P2_MM_FONTS on_blocked={} off_blocked={}", mm_blocked.blocked_count, mm_off.blocked_count);

        // (3) Shields site toggle OFF -> reload (0 blocked), then ON -> reload (>0 blocked)
        if let Ok(mut w) = self.shared_state.write() {
            w.config.disabled_shields_hosts.insert("127.0.0.1".to_string());
        }
        tab.navigate(&format!("{base}/proc"), &self.shared_state);
        pump_wait(700);
        let shields_off_cnt = self.shared_state.read().map(|g| g.blocked_count_for_page(tab.id)).unwrap_or(99);
        if shields_off_cnt != 0 {
            fail(&format!("expected 0 blocked when shields disabled for site, got {shields_off_cnt}"));
        }
        if let Ok(mut w) = self.shared_state.write() {
            w.config.disabled_shields_hosts.remove("127.0.0.1");
        }
        tab.navigate(&format!("{base}/proc"), &self.shared_state);
        pump_wait(700);
        let shields_on_cnt = self.shared_state.read().map(|g| g.blocked_count_for_page(tab.id)).unwrap_or(0);
        if shields_on_cnt == 0 {
            fail("expected >0 blocked after re-enabling shields for site");
        }
        println!("VERIFY_P2_SITE_TOGGLE off_blocked={shields_off_cnt} on_blocked={shields_on_cnt}");

        // (4) Live filter list download (Peter Lowe's list) -> check rule count before/after
        let rules_before = self.shared_state.read().map(|g| g.engine.active_rules_count).unwrap_or(0);
        let plowe_cfg = self.shared_state.read().ok().and_then(|g| {
            g.config.filter_lists.iter().find(|l| l.id == "peter_lowe" || l.id == "plowe").cloned()
        });
        let dl_res = plowe_cfg.as_ref().map(crate::adblock_engine::download_filter_list);
        let mut rules_after_dl = rules_before;
        match &dl_res {
            Some(Ok(cnt)) => {
                if let Ok(mut w) = self.shared_state.write() {
                    if let Some(item) = w.config.filter_lists.iter_mut().find(|l| l.id == "peter_lowe" || l.id == "plowe") {
                        item.enabled = true;
                        item.rule_count = *cnt;
                        item.last_updated = Some("verified".to_string());
                    }
                    let _ = w.config.save();
                    rules_after_dl = crate::app_core::rebuild_and_persist_engine(&mut w);
                }
            }
            Some(Err(e)) => {
                eprintln!("VERIFY_P2_LIVE_DL_WARN: {e}");
            }
            None => {
                eprintln!("VERIFY_P2_LIVE_DL_WARN: peter_lowe list not found in config");
            }
        }
        println!("VERIFY_P2_LIVE_DL rules_before={rules_before} rules_after={rules_after_dl} result={dl_res:?}");

        // (5) Custom rules + (6) Scriptlets & procedural filters (:has-text, :upward, :style, :remove)
        if let Ok(mut w) = self.shared_state.write() {
            for r in [
                "127.0.0.1##.custom-rule-target",
                "127.0.0.1##+js(set-constant, __shieldTestFlag, 42)",
                "127.0.0.1##span:has-text(HideMe):upward(1)",
                "127.0.0.1###stylebox:style(border-left: 7px solid rgb(255, 0, 0) !important)",
                "127.0.0.1###removebox:remove()",
                "||127.0.0.1/ws-blocked^$websocket",
            ] {
                if !w.config.custom_rules.iter().any(|x| x == r) {
                    w.config.custom_rules.push(r.to_string());
                }
            }
            let _ = w.config.save();
            let _ = crate::app_core::rebuild_and_persist_engine(&mut w);
        }
        tab.navigate(&format!("{base}/proc"), &self.shared_state);
        let mut proc_check = String::new();
        let mut style_ok = false;
        for _ in 0..20 {
            pump_wait(250);
            let raw = tab
                .eval_script_sync(
                    "JSON.stringify({custom:getComputedStyle(document.querySelector('.custom-rule-target')).display, flag:window.__shieldTestFlag, upward:getComputedStyle(document.getElementById('upward_parent')).display, style:getComputedStyle(document.getElementById('stylebox')).borderLeftWidth, removed:document.getElementById('removebox')===null})",
                )
                .unwrap_or_default();
            proc_check = serde_json::from_str::<String>(&raw).unwrap_or(raw);
            style_ok = proc_check
                .split("\"style\":\"")
                .nth(1)
                .and_then(|tail| tail.split('"').next())
                .and_then(|val| val.trim_end_matches("px").parse::<f64>().ok())
                .map(|v| (v - 7.0).abs() < 1.5)
                .unwrap_or(false);
            if proc_check.contains("\"flag\":42")
                && proc_check.contains("\"upward\":\"none\"")
                && style_ok
                && proc_check.contains("\"removed\":true")
                && proc_check.contains("\"custom\":\"none\"")
            {
                break;
            }
        }
        let cosmetic_dbg = self.shared_state.read().ok().map(|g| {
            let p = g.cosmetic_for_url_cached(&format!("{base}/proc"));
            format!("css_len={} script_len={} has_flag={} script_head={}", p.css.len(), p.script.len(), p.script.contains("shieldTestFlag"), &p.script.chars().take(120).collect::<String>())
        }).unwrap_or_default();
        if !proc_check.contains("\"flag\":42")
            || !proc_check.contains("\"upward\":\"none\"")
            || !style_ok
            || !proc_check.contains("\"removed\":true")
            || !proc_check.contains("\"custom\":\"none\"")
        {
            fail(&format!("scriptlet/procedural check failed: {proc_check} dbg={cosmetic_dbg}"));
        }
        println!("VERIFY_P2_PROC_SCRIPTLET {proc_check} dbg={cosmetic_dbg}");

        // (7) WebSocket test: test whether WebResourceRequested blocks ws://127.0.0.1:{port}/ws-blocked
        let _ = tab.eval_script_sync(&format!("window.__ws = new WebSocket('ws://127.0.0.1:{port}/ws-blocked');"));
        pump_wait(500);
        let ws_reached_server = ws_hit_server.load(Ordering::Relaxed);
        let ws_blocked_in_engine = self
            .shared_state
            .read()
            .map(|g| g.blocked_for_page(tab.id).recent_blocked.iter().any(|b| b.url.contains("ws-blocked")))
            .unwrap_or(false);
        println!(
            "VERIFY_P2_WEBSOCKET server_received_handshake={ws_reached_server} blocked_by_engine={ws_blocked_in_engine}"
        );
    }

    #[cfg(debug_assertions)]
    fn run_phase3_verification(&self, mode: &str) {
        let fail = |reason: &str| -> ! {
            eprintln!("VERIFY_P3_FAIL: {reason}");
            std::process::exit(1);
        };
        let pump_wait = |ms: u64| {
            let start = std::time::Instant::now();
            let mut msg = MSG::default();
            while start.elapsed().as_millis() < ms as u128 {
                unsafe {
                    while windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                        &mut msg,
                        None,
                        0,
                        0,
                        windows::Win32::UI::WindowsAndMessaging::PM_REMOVE,
                    )
                    .as_bool()
                    {
                        let _ = TranslateMessage(&msg);
                        let _ = DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        };
        let eval_string = |tab: &TabWebView, js: &str| -> String {
            let raw = tab.eval_script_sync(js).unwrap_or_default();
            serde_json::from_str::<String>(&raw).unwrap_or(raw)
        };
        let home_action = |tab: &TabWebView| -> String {
            eval_string(tab, "document.querySelector('.search-form')?.action || ''")
        };
        let btn_label = |win: &AppWindow| -> String {
            win.controls
                .borrow()
                .as_ref()
                .map(|c| read_window_text(c.btn_search))
                .unwrap_or_default()
        };
        let cfg_json = || -> serde_json::Value {
            let raw = std::fs::read_to_string(BrowserConfig::config_path()).unwrap_or_default();
            serde_json::from_str(&raw).unwrap_or_default()
        };

        let tab = self
            .tabs
            .borrow()
            .first()
            .cloned()
            .unwrap_or_else(|| fail("no initial tab"));

        if mode == "2" {
            let json = cfg_json();
            let normal = json["search_engine"].as_str().unwrap_or("");
            let private = json["private_search_engine"].as_str().unwrap_or("");
            if normal != "BraveSearch" || private != "DuckDuckGo" {
                fail(&format!(
                    "search engines did not survive restart: normal={normal} private={private}"
                ));
            }
            let normal_btn = btn_label(self);
            if normal_btn != "Brave" {
                fail(&format!("normal toolbar label after restart: {normal_btn}"));
            }
            tab.navigate("shield://home", &self.shared_state);
            pump_wait(700);
            let normal_action = home_action(&tab);
            if normal_action != "https://search.brave.com/search" {
                fail(&format!("normal home action after restart: {normal_action}"));
            }
            let mgr = self.manager.upgrade().unwrap();
            let priv_win = mgr
                .open_window(true, "shield://home")
                .unwrap_or_else(|e| fail(&e));
            pump_wait(700);
            let priv_btn = btn_label(&priv_win);
            let ptab = priv_win.tabs.borrow().first().cloned().unwrap();
            let priv_action = home_action(&ptab);
            unsafe { let _ = DestroyWindow(priv_win.hwnd); }
            if priv_btn != "DDG" || priv_action != "https://duckduckgo.com/" {
                fail(&format!(
                    "private window after restart: btn={priv_btn} action={priv_action}"
                ));
            }
            println!(
                "VERIFY_P3_RESTART normal_btn={normal_btn} normal_action={normal_action} priv_btn={priv_btn} priv_action={priv_action}"
            );
            return;
        }

        // (1) Defaults and only the two permitted search engines.
        let initial = BrowserConfig::load();
        if initial.search_engine != SearchEngine::BraveSearch
            || initial.private_search_engine != SearchEngine::BraveSearch
        {
            fail("default search engines should be Brave Search for normal and private tabs");
        }
        tab.navigate("shield://home", &self.shared_state);
        pump_wait(700);
        let default_action = home_action(&tab);
        let default_btn = btn_label(self);
        if default_action != "https://search.brave.com/search" || default_btn != "Brave" {
            fail(&format!(
                "default home/toolbar mismatch: action={default_action} btn={default_btn}"
            ));
        }
        let ctrl = *self.controls.borrow();
        let ctrl = ctrl.as_ref().unwrap();
        if ctrl.btn_search.0.is_null() || ctrl.btn_menu.0.is_null() {
            fail("missing search engine or settings menu toolbar button");
        }

        // (2) Normal = DuckDuckGo, Private = Brave Search.
        if let Ok(mut w) = self.shared_state.write() {
            w.config.search_engine = SearchEngine::DuckDuckGo;
            w.config.private_search_engine = SearchEngine::BraveSearch;
            let _ = w.config.save();
        }
        unsafe {
            let _ = PostMessageW(
                Some(self.hwnd),
                WM_APP_SEARCH_ENGINE_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
        pump_wait(200);
        let ddg_btn = btn_label(self);
        let ddg_action = home_action(&tab);
        if ddg_btn != "DDG" || ddg_action != "https://duckduckgo.com/" {
            fail(&format!(
                "normal DDG switch failed: btn={ddg_btn} action={ddg_action}"
            ));
        }
        let expected_ddg = crate::privacy::resolve_omnibox_input("rust browser adblock", SearchEngine::DuckDuckGo);
        let expected_brave = crate::privacy::resolve_omnibox_input("rust browser adblock", SearchEngine::BraveSearch);
        if expected_ddg != "https://duckduckgo.com/?q=rust+browser+adblock"
            || expected_brave != "https://search.brave.com/search?q=rust+browser+adblock"
        {
            fail("omnibox engine URL resolution mismatch");
        }
        let query_w = wide_null("rust browser adblock");
        unsafe {
            let _ = SendMessageW(
                ctrl.omnibox,
                windows::Win32::UI::WindowsAndMessaging::WM_SETTEXT,
                Some(WPARAM(0)),
                Some(LPARAM(query_w.as_ptr() as isize)),
            );
        }
        self.submit_omnibox();
        let normal_omnibox_url = tab.url();
        if normal_omnibox_url != expected_ddg {
            fail(&format!("normal omnibox submitted to {normal_omnibox_url}, expected {expected_ddg}"));
        }
        tab.navigate("shield://home", &self.shared_state);
        pump_wait(250);

        let mgr = self.manager.upgrade().unwrap();
        let priv_win = mgr
            .open_window(true, "shield://home")
            .unwrap_or_else(|e| fail(&e));
        pump_wait(700);
        let ptab = priv_win.tabs.borrow().first().cloned().unwrap();
        let priv_btn = btn_label(&priv_win);
        let priv_action = home_action(&ptab);
        if priv_btn != "Brave" || priv_action != "https://search.brave.com/search" {
            fail(&format!(
                "private Brave switch failed: btn={priv_btn} action={priv_action}"
            ));
        }
        let priv_query_w = wide_null("rust browser adblock");
        let priv_omni = priv_win.controls.borrow().as_ref().unwrap().omnibox;
        unsafe {
            let _ = SendMessageW(
                priv_omni,
                windows::Win32::UI::WindowsAndMessaging::WM_SETTEXT,
                Some(WPARAM(0)),
                Some(LPARAM(priv_query_w.as_ptr() as isize)),
            );
        }
        priv_win.submit_omnibox();
        let priv_omnibox_url = ptab.url();
        if priv_omnibox_url != expected_brave {
            fail(&format!(
                "private omnibox submitted to {priv_omnibox_url}, expected {expected_brave}"
            ));
        }
        println!(
            "VERIFY_P3_ENGINES ddg_omnibox={normal_omnibox_url} brave_omnibox={priv_omnibox_url}"
        );

        // (3) Switch to Normal = Brave Search, Private = DuckDuckGo and persist for restart check.
        if let Ok(mut w) = self.shared_state.write() {
            w.config.search_engine = SearchEngine::BraveSearch;
            w.config.private_search_engine = SearchEngine::DuckDuckGo;
            let _ = w.config.save();
        }
        unsafe {
            let _ = PostMessageW(
                Some(self.hwnd),
                WM_APP_SEARCH_ENGINE_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
        pump_wait(250);
        let json = cfg_json();
        if json["search_engine"] != "BraveSearch" || json["private_search_engine"] != "DuckDuckGo" {
            fail(&format!("config.json did not persist both engines: {json}"));
        }
        let normal_btn = btn_label(self);
        let priv_btn = btn_label(&priv_win);
        if normal_btn != "Brave" || priv_btn != "DDG" {
            fail(&format!(
                "cross-window search button sync failed: normal={normal_btn} private={priv_btn}"
            ));
        }
        ptab.navigate("shield://home", &self.shared_state);
        tab.navigate("shield://home", &self.shared_state);
        pump_wait(700);
        let normal_action = home_action(&tab);
        let priv_action = home_action(&ptab);
        if normal_action != "https://search.brave.com/search"
            || priv_action != "https://duckduckgo.com/"
        {
            fail(&format!(
                "per-window home action mismatch: normal={normal_action} private={priv_action}"
            ));
        }
        println!(
            "VERIFY_P3_SELECTION normal_btn={normal_btn} normal_action={normal_action} priv_btn={priv_btn} priv_action={priv_action}"
        );

        // (4) Zoom shortcuts & native WebView2 Find API.
        let z_start = tab.zoom_factor().unwrap_or_else(|e| fail(&e));
        let z_in = tab.adjust_zoom(ShortcutAction::ZoomIn).unwrap_or_else(|e| fail(&e));
        let z_out = tab.adjust_zoom(ShortcutAction::ZoomOut).unwrap_or_else(|e| fail(&e));
        let z_reset = tab.adjust_zoom(ShortcutAction::ZoomReset).unwrap_or_else(|e| fail(&e));
        if (z_start - 1.0).abs() > 0.01
            || (z_in - 1.1).abs() > 0.01
            || (z_out - 1.0).abs() > 0.01
            || (z_reset - 1.0).abs() > 0.01
        {
            fail(&format!("zoom steps invalid: {z_start} {z_in} {z_out} {z_reset}"));
        }
        let env = self.environment.borrow().clone().unwrap_or_else(|| fail("missing WebView2 environment"));
        tab.start_find(&env).unwrap_or_else(|e| fail(&e));
        tab.stop_find().unwrap_or_else(|e| fail(&e));
        println!("VERIFY_P3_ZOOM_FIND zoom_in={z_in:.2} zoom_out={z_out:.2} zoom_reset={z_reset:.2} find_ok=true");

        unsafe { let _ = DestroyWindow(priv_win.hwnd); }
        pump_wait(150);
    }

    fn paint(&self, hdc: HDC) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let width = rc.right.max(1);
        let dpi = self.dpi.get();
        let strip_h = scale_dpi(BASE_TAB_STRIP_H, dpi);
        let toolbar_h = scale_dpi(BASE_TOOLBAR_H, dpi);
        let chrome_h = (strip_h + toolbar_h).min(rc.bottom.max(1));

        // Double-buffered GDI paint for the chrome region only (WebView2 owns below).
        unsafe {
            let mem_dc = CreateCompatibleDC(Some(hdc));
            let bmp = CreateCompatibleBitmap(hdc, width, chrome_h);
            let old_bmp = SelectObject(mem_dc, HGDIOBJ::from(bmp));

            let gdi = self.gdi.borrow();
            let strip_rect = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: strip_h,
            };
            if self.is_private_window {
                let priv_bg = CreateSolidBrush(COLOR_BG_PRIVATE);
                FillRect(mem_dc, &strip_rect, priv_bg);
                let _ = DeleteObject(HGDIOBJ::from(priv_bg));
            } else {
                FillRect(mem_dc, &strip_rect, gdi.bg_brush);
            }

            let toolbar_rect = RECT {
                left: 0,
                top: strip_h,
                right: width,
                bottom: chrome_h,
            };
            if self.is_private_window {
                let priv_tb = CreateSolidBrush(COLOR_TOOLBAR_PRIVATE);
                FillRect(mem_dc, &toolbar_rect, priv_tb);
                let _ = DeleteObject(HGDIOBJ::from(priv_tb));
            } else {
                FillRect(mem_dc, &toolbar_rect, gdi.toolbar_brush);
            }

            // Bottom hairline divider between toolbar and WebView2 content.
            let divider = RECT {
                left: 0,
                top: (chrome_h - 1).max(0),
                right: width,
                bottom: chrome_h,
            };
            let border_brush = CreateSolidBrush(COLOR_BORDER);
            FillRect(mem_dc, &divider, border_brush);

            // Draw tab pills.
            let tabs_snapshot: Vec<(String, bool, bool, bool, bool)> = self
                .tabs
                .borrow()
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    (
                        t.title(),
                        t.is_private,
                        t.is_loading(),
                        i == self.active_index.get(),
                        t.is_sleeping.get(),
                    )
                })
                .collect();
            let layout = compute_tab_layout(width, dpi, tabs_snapshot.len());
            let hover = self.hover_hit.get();
            let old_font = SelectObject(mem_dc, HGDIOBJ::from(gdi.tab_font));
            SetBkMode(mem_dc, TRANSPARENT);

            for (idx, (title, is_private, is_loading, is_active, is_sleeping)) in
                tabs_snapshot.into_iter().enumerate()
            {
                let tr = &layout.tabs[idx];
                let is_hovered = matches!(hover, TabHit::Tab(h) | TabHit::Close(h) if h == idx);
                let fill_color = if is_sleeping {
                    COLOR_TAB_SLEEPING
                } else {
                    match (is_private, is_active, is_hovered) {
                        (true, true, _) => COLOR_TAB_PRIVATE_ACTIVE,
                        (true, false, true) => COLOR_TAB_PRIVATE_HOVER,
                        (true, false, false) => COLOR_TAB_PRIVATE_INACTIVE,
                        (false, true, _) => COLOR_TAB_ACTIVE,
                        (false, false, true) => COLOR_TAB_HOVER,
                        (false, false, false) => COLOR_TAB_INACTIVE,
                    }
                };

                let pill_brush = CreateSolidBrush(fill_color);
                FillRect(mem_dc, &tr.pill, pill_brush);
                let _ = DeleteObject(HGDIOBJ::from(pill_brush));

                // Top accent bar on active tab (purple for private, teal for normal).
                if is_active && !is_sleeping {
                    let accent = if is_private {
                        COLOR_ACCENT_PRIVATE
                    } else {
                        COLOR_ACCENT_NORMAL
                    };
                    let accent_brush = CreateSolidBrush(accent);
                    let accent_rect = RECT {
                        left: tr.pill.left,
                        top: tr.pill.top,
                        right: tr.pill.right,
                        bottom: tr.pill.top + scale_dpi(2, dpi).max(2),
                    };
                    FillRect(mem_dc, &accent_rect, accent_brush);
                    let _ = DeleteObject(HGDIOBJ::from(accent_brush));
                }

                // Subtle left status dot (purple for private tabs, teal while loading).
                // Sleeping tabs skip the status dot.
                let mut text_left = tr.pill.left + scale_dpi(10, dpi);
                if !is_sleeping && (is_private || is_loading) {
                    let dot_sz = scale_dpi(6, dpi).max(5);
                    let dot_y = tr.pill.top + (tr.pill.bottom - tr.pill.top - dot_sz) / 2;
                    let dot_rect = RECT {
                        left: text_left,
                        top: dot_y,
                        right: text_left + dot_sz,
                        bottom: dot_y + dot_sz,
                    };
                    let dot_color = if is_private {
                        COLOR_ACCENT_PRIVATE
                    } else {
                        COLOR_ACCENT_NORMAL
                    };
                    let dot_brush = CreateSolidBrush(dot_color);
                    FillRect(mem_dc, &dot_rect, dot_brush);
                    let _ = DeleteObject(HGDIOBJ::from(dot_brush));
                    text_left += dot_sz + scale_dpi(6, dpi);
                }

                let mut text_rect = RECT {
                    left: text_left,
                    top: tr.pill.top,
                    right: (tr.close.left - scale_dpi(4, dpi)).max(text_left),
                    bottom: tr.pill.bottom,
                };
                SetTextColor(
                    mem_dc,
                    if is_sleeping {
                        COLOR_TEXT_DISABLED
                    } else if is_active {
                        COLOR_TEXT
                    } else {
                        COLOR_TEXT_MUTED
                    },
                );
                let mut display_title = title.clone();
                if is_sleeping {
                    display_title = format!("{title} (sleeping)");
                }
                let mut title_u16: Vec<u16> = display_title.encode_utf16().collect();
                if !title_u16.is_empty() {
                    DrawTextW(
                        mem_dc,
                        &mut title_u16,
                        &mut text_rect,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }

                // Close '×' button.
                let close_hovered = hover == TabHit::Close(idx);
                if close_hovered {
                    let close_brush = CreateSolidBrush(COLOR_CLOSE_HOVER);
                    FillRect(mem_dc, &tr.close, close_brush);
                    let _ = DeleteObject(HGDIOBJ::from(close_brush));
                }
                let mut close_rect = tr.close;
                SetTextColor(
                    mem_dc,
                    if close_hovered { COLOR_TEXT } else { COLOR_TEXT_MUTED },
                );
                let mut close_u16: Vec<u16> = "×".encode_utf16().collect();
                DrawTextW(
                    mem_dc,
                    &mut close_u16,
                    &mut close_rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
            }

            // '+' New Tab button.
            let plus_hovered = hover == TabHit::NewTab;
            if plus_hovered {
                let plus_brush = CreateSolidBrush(COLOR_BTN_HOVER);
                FillRect(mem_dc, &layout.new_tab_btn, plus_brush);
                let _ = DeleteObject(HGDIOBJ::from(plus_brush));
            }
            let _ = SelectObject(mem_dc, HGDIOBJ::from(gdi.icon_font));
            SetTextColor(
                mem_dc,
                if plus_hovered { COLOR_TEXT } else { COLOR_TEXT_MUTED },
            );
            let mut plus_rect = layout.new_tab_btn;
            let mut plus_u16: Vec<u16> = "+".encode_utf16().collect();
            DrawTextW(
                mem_dc,
                &mut plus_u16,
                &mut plus_rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            // Omnibox rounded dark container + focus ring.
            let omni = self.omnibox_rect.get();
            let focus_color = if self.omnibox_focused.get() {
                if self.active_is_private() {
                    COLOR_ACCENT_PRIVATE
                } else {
                    COLOR_ACCENT_NORMAL
                }
            } else {
                COLOR_OMNIBOX_BORDER
            };
            let pen = CreatePen(PS_SOLID, 1, focus_color);
            let old_pen = SelectObject(mem_dc, HGDIOBJ::from(pen));
            let old_brush = SelectObject(mem_dc, HGDIOBJ::from(gdi.omnibox_brush));
            let radius = scale_dpi(8, dpi);
            let _ = RoundRect(
                mem_dc,
                omni.left,
                omni.top,
                omni.right,
                omni.bottom,
                radius,
                radius,
            );
            let _ = SelectObject(mem_dc, old_brush);
            let _ = SelectObject(mem_dc, old_pen);
            let _ = DeleteObject(HGDIOBJ::from(pen));

            let _ = SelectObject(mem_dc, old_font);
            let _ = DeleteObject(HGDIOBJ::from(border_brush));

            let _ = BitBlt(hdc, 0, 0, width, chrome_h, Some(mem_dc), 0, 0, SRCCOPY);
            let _ = SelectObject(mem_dc, old_bmp);
            let _ = DeleteObject(HGDIOBJ::from(bmp));
            let _ = DeleteDC(mem_dc);
        }
    }

    fn draw_owner_button(&self, dis: &DRAWITEMSTRUCT) {
        let is_private_btn = dis.CtlID == ID_BTN_PRIVATE as u32;
        let selected = (dis.itemState.0 & ODS_SELECTED.0) != 0;
        let disabled = (dis.itemState.0 & ODS_DISABLED.0) != 0;
        let dpi = self.dpi.get();

        let bg = if selected {
            COLOR_BTN_PRESSED
        } else if is_private_btn {
            COLOR_PRIVATE_BTN_BG
        } else {
            COLOR_TOOLBAR
        };
        let border = if is_private_btn {
            COLOR_ACCENT_PRIVATE
        } else if selected {
            COLOR_OMNIBOX_BORDER
        } else {
            COLOR_TOOLBAR
        };
        let fg = if disabled {
            COLOR_TEXT_DISABLED
        } else if is_private_btn {
            rgb(0xd8, 0xb4, 0xfe)
        } else {
            COLOR_TEXT
        };

        let label = read_window_text(dis.hwndItem);
        unsafe {
            let bg_brush = CreateSolidBrush(bg);
            let pen = CreatePen(PS_SOLID, 1, border);
            let outer_brush = self.gdi.borrow().toolbar_brush;
            FillRect(dis.hDC, &dis.rcItem, outer_brush);

            let old_pen = SelectObject(dis.hDC, HGDIOBJ::from(pen));
            let old_brush = SelectObject(dis.hDC, HGDIOBJ::from(bg_brush));
            let radius = scale_dpi(6, dpi);
            let _ = RoundRect(
                dis.hDC,
                dis.rcItem.left,
                dis.rcItem.top,
                dis.rcItem.right,
                dis.rcItem.bottom,
                radius,
                radius,
            );
            let _ = SelectObject(dis.hDC, old_brush);
            let _ = SelectObject(dis.hDC, old_pen);
            let _ = DeleteObject(HGDIOBJ::from(pen));
            let _ = DeleteObject(HGDIOBJ::from(bg_brush));

            let gdi = self.gdi.borrow();
            let font = if is_private_btn {
                gdi.tab_font
            } else {
                gdi.icon_font
            };
            let old_font = SelectObject(dis.hDC, HGDIOBJ::from(font));
            SetBkMode(dis.hDC, TRANSPARENT);
            SetTextColor(dis.hDC, fg);
            let mut rect = dis.rcItem;
            let mut text_u16: Vec<u16> = label.encode_utf16().collect();
            if !text_u16.is_empty() {
                DrawTextW(
                    dis.hDC,
                    &mut text_u16,
                    &mut rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
            }
            let _ = SelectObject(dis.hDC, old_font);
        }
    }

    fn handle_mouse_move(&self, x: i32, y: i32) {
        if !self.tracking_mouse.get() {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            if unsafe { TrackMouseEvent(&mut tme) }.is_ok() {
                self.tracking_mouse.set(true);
            }
        }
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let layout = compute_tab_layout(rc.right, self.dpi.get(), self.tabs.borrow().len());
        let hit = hit_test_tab_strip(&layout, x, y);
        if hit != self.hover_hit.get() {
            self.hover_hit.set(hit);
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), Some(&layout.strip), false);
            }
        }
    }

    fn handle_left_click(&self, x: i32, y: i32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let layout = compute_tab_layout(rc.right, self.dpi.get(), self.tabs.borrow().len());
        match hit_test_tab_strip(&layout, x, y) {
            TabHit::NewTab => {
                if let Err(err) = self.open_tab("shield://home", self.is_private_window) {
                    show_message_box(Some(self.hwnd), "Failed to Open Tab", &err, true);
                }
            }
            TabHit::Tab(idx) => {
                let tab = self.tabs.borrow().get(idx).cloned();
                if let Some(tab) = tab {
                    if tab.is_sleeping.get() {
                        self.wake_tab(idx);
                        self.note_tab_activity(idx);
                    } else {
                        self.switch_to_tab(idx);
                    }
                }
            }
            TabHit::Close(idx) => self.close_tab(idx),
            TabHit::None => {
                // Click in content area — wake the active tab if it's sleeping
                let active_idx = self.active_index.get();
                if let Some(tab) = self.tabs.borrow().get(active_idx).cloned() {
                    if tab.is_sleeping.get() {
                        self.wake_tab(active_idx);
                        self.note_tab_activity(active_idx);
                    }
                }
            }
        }
    }

    /// Show a tab-specific context menu when right-clicking a tab:
    /// Sleep, Sleep All, Duplicate, Close. Right-click elsewhere → no menu.
    fn handle_context_menu(&self, x: i32, y: i32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let layout = compute_tab_layout(rc.right, self.dpi.get(), self.tabs.borrow().len());
        let hit = hit_test_tab_strip(&layout, x, y);

        // Only show a tab context menu when right-clicking directly on a tab pill.
        let tab_idx = match hit {
            TabHit::Tab(idx) => Some(idx),
            _ => None,
        };
        self.ctx_menu_tab.set(tab_idx);

        if tab_idx.is_none() {
            return; // right-click elsewhere: no menu
        }

        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }

        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };

        let tab = self.tabs.borrow().get(tab_idx.unwrap()).cloned();
        if let Some(tab) = tab {
            let label = if tab.is_sleeping.get() { "Wake Tab" } else { "Sleep Tab" };
            let text = wide_null(label);
            unsafe {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    ID_CTX_SLEEP as usize,
                    PCWSTR::from_raw(text.as_ptr()),
                );
            }
            let text = wide_null("Sleep All Tabs");
            unsafe {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    ID_CTX_SLEEP_ALL as usize,
                    PCWSTR::from_raw(text.as_ptr()),
                );
            }
            let text = wide_null("Duplicate Tab");
            unsafe {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    ID_CTX_DUPLICATE as usize,
                    PCWSTR::from_raw(text.as_ptr()),
                );
            }
            let _ = unsafe {
                AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())
            };
            let text = wide_null("Close Tab");
            unsafe {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    ID_CTX_CLOSE as usize,
                    PCWSTR::from_raw(text.as_ptr()),
                );
            }
        }

        let cmd = unsafe {
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                None,
                self.hwnd,
                None,
            )
            .0
        };
        unsafe {
            let _ = DestroyMenu(menu);
        }

        match cmd as u16 {
            ID_CTX_SLEEP => {
                if let Some(idx) = tab_idx {
                    let tab = self.tabs.borrow().get(idx).cloned();
                    if let Some(tab) = tab {
                        if tab.is_sleeping.get() {
                            self.wake_tab(idx);
                        } else {
                            self.sleep_tab_at(idx);
                        }
                    }
                }
            }
            ID_CTX_SLEEP_ALL => {
                self.sleep_all_tabs();
            }
            ID_CTX_DUPLICATE => {
                if let Some(idx) = tab_idx {
                    self.duplicate_tab(idx).ok();
                }
            }
            ID_CTX_CLOSE => {
                if let Some(idx) = tab_idx {
                    self.close_tab(idx);
                }
            }
            _ => {}
        }
        self.ctx_menu_tab.set(None);
    }

    fn handle_middle_click(&self, x: i32, y: i32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let layout = compute_tab_layout(rc.right, self.dpi.get(), self.tabs.borrow().len());
        if let TabHit::Tab(idx) | TabHit::Close(idx) = hit_test_tab_strip(&layout, x, y) {
            self.close_tab(idx);
        }
    }

    fn handle_dpi_changed(&self, new_dpi: u32, suggested_rect: *const RECT) {
        let dpi = new_dpi.max(96);
        self.dpi.set(dpi);
        self.gdi.borrow_mut().recreate_fonts(dpi);
        self.apply_fonts();
        if !suggested_rect.is_null() {
            let r = unsafe { *suggested_rect };
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        self.layout_chrome();
        self.invalidate_chrome();
        let popup = *self.zoom_popup_hwnd.borrow();
        if let Some(popup) = popup {
            if !popup.is_invalid() && unsafe { IsWindowVisible(popup).as_bool() } {
                let pct = self.zoom_popup_percent.get();
                self.show_zoom_popup(pct);
            }
        }
    }

    /// Registers the zoom popup class once per process.
    fn ensure_zoom_popup_class(&self) -> Result<(), String> {
        let hmodule = unsafe { GetModuleHandleW(None) }.map_err(|e| e.message())?;
        let hinstance = HINSTANCE::from(hmodule);
        let class_w = wide_null(ZOOM_POPUP_CLASS_NAME);
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(zoom_popup_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: Default::default(),
            hCursor: cursor,
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR::from_raw(class_w.as_ptr()),
            hIconSm: Default::default(),
        };
        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 {
            let err = windows::core::Error::from_win32();
            // 1410 = ERROR_CLASS_ALREADY_EXISTS
            if err.code().0 as u32 != 0x8007_0582 {
                return Err(format!("RegisterClassExW(zoom popup) failed: {}", err.message()));
            }
        }
        Ok(())
    }

    fn ensure_zoom_popup(&self) -> Option<HWND> {
        if let Some(h) = *self.zoom_popup_hwnd.borrow() {
            if !h.is_invalid() {
                return Some(h);
            }
        }
        if self.ensure_zoom_popup_class().is_err() {
            return None;
        }
        let hmodule = unsafe { GetModuleHandleW(None) }.ok()?;
        let hinstance = HINSTANCE::from(hmodule);
        let class_w = wide_null(ZOOM_POPUP_CLASS_NAME);
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                PCWSTR::from_raw(class_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                scale_dpi(208, self.dpi.get()),
                scale_dpi(40, self.dpi.get()),
                Some(self.hwnd),
                None,
                Some(hinstance),
                Some(self as *const AppWindow as *mut c_void),
            )
        }
        .ok()?;
        *self.zoom_popup_hwnd.borrow_mut() = Some(hwnd);
        Some(hwnd)
    }

    fn reposition_zoom_popup(&self) {
        let popup = *self.zoom_popup_hwnd.borrow();
        let Some(popup) = popup else {
            return;
        };
        if popup.is_invalid() || !unsafe { IsWindowVisible(popup).as_bool() } {
            return;
        }
        let pct = self.zoom_popup_percent.get();
        self.show_zoom_popup(pct);
    }

    fn show_zoom_popup(&self, percent: i32) {
        let Some(popup) = self.ensure_zoom_popup() else {
            return;
        };
        self.zoom_popup_percent.set(percent);
        let dpi = self.dpi.get();
        let w = scale_dpi(208, dpi);
        let h = scale_dpi(40, dpi);
        let btn_shield = self.controls.borrow().as_ref().map(|c| c.btn_shield);
        let mut shield_rect = RECT::default();
        let mut main_rect = RECT::default();
        unsafe {
            if let Some(btn) = btn_shield {
                let _ = GetWindowRect(btn, &mut shield_rect);
            }
            let _ = GetWindowRect(self.hwnd, &mut main_rect);
        }
        // Anchor just below the Shields button, clamped to the main window bounds.
        let mut x = shield_rect.left + (shield_rect.right - shield_rect.left - w) / 2;
        let y = shield_rect.bottom + scale_dpi(6, dpi);
        if x < main_rect.left {
            x = main_rect.left + scale_dpi(6, dpi);
        }
        if x + w > main_rect.right {
            x = main_rect.right - w - scale_dpi(6, dpi);
        }
        unsafe {
            let _ = SetWindowPos(
                popup,
                None,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(popup, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(Some(popup), None, true);
            let _ = SetTimer(Some(self.hwnd), ZOOM_POPUP_TIMER_ID, 250, None);
        }
        self.zoom_popup_last_interaction.set(Instant::now());
    }

    fn hide_zoom_popup(&self) {
        let popup = *self.zoom_popup_hwnd.borrow();
        if let Some(popup) = popup {
            if !popup.is_invalid() {
                unsafe {
                    let _ = ShowWindow(popup, SW_HIDE);
                }
            }
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), ZOOM_POPUP_TIMER_ID);
        }
        self.zoom_popup_mouse_over.set(false);
        self.zoom_popup_hover.set(-1);
    }

    fn destroy_zoom_popup(&self) {
        let popup = self.zoom_popup_hwnd.borrow_mut().take();
        if let Some(popup) = popup {
            if !popup.is_invalid() {
                unsafe {
                    let _ = DestroyWindow(popup);
                }
            }
        }
    }

    fn note_zoom_popup_interaction(&self) {
        self.zoom_popup_last_interaction.set(Instant::now());
    }

    fn check_zoom_popup_timeout(&self) {
        if self.zoom_popup_mouse_over.get() {
            return;
        }
        if self.zoom_popup_last_interaction.get().elapsed().as_millis() >= 3000 {
            self.hide_zoom_popup();
        }
    }

    fn zoom_popup_zone(&self, x: i32, y: i32) -> i32 {
        let dpi = self.dpi.get();
        if y < scale_dpi(6, dpi) || y > scale_dpi(34, dpi) {
            return -1;
        }
        let minus = scale_dpi(6, dpi)..scale_dpi(38, dpi);
        let plus = scale_dpi(106, dpi)..scale_dpi(138, dpi);
        let reset = scale_dpi(144, dpi)..scale_dpi(202, dpi);
        if minus.contains(&x) {
            0
        } else if plus.contains(&x) {
            1
        } else if reset.contains(&x) {
            2
        } else {
            -1
        }
    }

    fn handle_zoom_popup_click(&self, zone: i32) {
        self.note_zoom_popup_interaction();
        match zone {
            0 => self.handle_shortcut(ShortcutAction::ZoomOut),
            1 => self.handle_shortcut(ShortcutAction::ZoomIn),
            2 => self.handle_shortcut(ShortcutAction::ZoomReset),
            _ => {}
        }
        // Keep the number live even if ZoomFactorChanged is delayed.
        if let Some(tab) = self.tabs.borrow().get(self.active_index.get()).cloned() {
            let pct = (tab.meta.borrow().zoom_factor * 100.0).round() as i32;
            self.zoom_popup_percent.set(pct);
        }
        if let Some(popup) = *self.zoom_popup_hwnd.borrow() {
            unsafe {
                let _ = InvalidateRect(Some(popup), None, true);
            }
        }
    }

    fn paint_zoom_popup(&self, hdc: HDC) {
        let dpi = self.dpi.get();
        let w = scale_dpi(208, dpi);
        let h = scale_dpi(40, dpi);
        unsafe {
            let bg = CreateSolidBrush(COLOR_TOOLBAR);
            let border = CreateSolidBrush(COLOR_BORDER);
            let btn_bg = CreateSolidBrush(COLOR_OMNIBOX_BG);
            let btn_hover = CreateSolidBrush(COLOR_BTN_PRESSED);
            FillRect(hdc, &RECT { left: 0, top: 0, right: w, bottom: h }, border);
            FillRect(
                hdc,
                &RECT {
                    left: 1,
                    top: 1,
                    right: w - 1,
                    bottom: h - 1,
                },
                bg,
            );
            let hover = self.zoom_popup_hover.get();
            let zones = [
                (scale_dpi(6, dpi), scale_dpi(38, dpi)),
                (scale_dpi(106, dpi), scale_dpi(138, dpi)),
                (scale_dpi(144, dpi), scale_dpi(202, dpi)),
            ];
            for (i, (left, right)) in zones.iter().enumerate() {
                let rect = RECT {
                    left: *left,
                    top: scale_dpi(6, dpi),
                    right: *right,
                    bottom: scale_dpi(34, dpi),
                };
                FillRect(hdc, &rect, if hover == i as i32 { btn_hover } else { btn_bg });
            }
            let gdi = self.gdi.borrow();
            let font = gdi.icon_font;
            let old_font = SelectObject(hdc, HGDIOBJ::from(font));
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLOR_TEXT);
            let labels = [
                (wide_null("\u{2212}"), zones[0].0, zones[0].1),
                (wide_null("+"), zones[1].0, zones[1].1),
                (wide_null("Reset"), zones[2].0, zones[2].1),
            ];
            for (text, left, right) in &labels {
                let mut rc = RECT {
                    left: *left,
                    top: scale_dpi(6, dpi),
                    right: *right,
                    bottom: scale_dpi(34, dpi),
                };
                let mut buf: Vec<u16> = text.iter().copied().take_while(|c| *c != 0).collect();
                DrawTextW(
                    hdc,
                    &mut buf,
                    &mut rc,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
            }
            let pct_text = format!("{}%", self.zoom_popup_percent.get());
            let mut pct_u16: Vec<u16> = pct_text.encode_utf16().collect();
            let mut pct_rc = RECT {
                left: scale_dpi(42, dpi),
                top: scale_dpi(6, dpi),
                right: scale_dpi(102, dpi),
                bottom: scale_dpi(34, dpi),
            };
            DrawTextW(
                hdc,
                &mut pct_u16,
                &mut pct_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            let _ = SelectObject(hdc, old_font);
            let _ = DeleteObject(HGDIOBJ::from(btn_hover));
            let _ = DeleteObject(HGDIOBJ::from(btn_bg));
            let _ = DeleteObject(HGDIOBJ::from(border));
            let _ = DeleteObject(HGDIOBJ::from(bg));
        }
    }

    fn on_destroy(&self) {
        self.destroyed.set(true);
        self.destroy_zoom_popup();
        if self.smoke_timer_active.replace(false) {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), SMOKE_TIMER_ID);
            }
        }
        let mut tabs: Vec<TabWebView> = self.tabs.borrow_mut().drain(..).collect();
        for tab in &mut tabs {
            tab.close();
        }
        *self.environment.borrow_mut() = None;
        if let Some(mgr) = self.manager.upgrade() {
            mgr.on_window_destroyed(self.hwnd);
        } else {
            unsafe { PostQuitMessage(0) };
        }
    }
}

fn read_window_text(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..copied as usize])
}

unsafe extern "system" fn omnibox_subclass_proc(
    hwnd: HWND,
    umsg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid_subclass: usize,
    dw_ref_data: usize,
) -> LRESULT {
    let main_hwnd = HWND(dw_ref_data as *mut c_void);
    match umsg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = is_key_down(VK_CONTROL.0 as i32);
            let shift = is_key_down(VK_SHIFT.0 as i32);
            if vk == VK_RETURN.0 && !ctrl && !shift {
                let _ = PostMessageW(Some(main_hwnd), WM_APP_SHORTCUT, WPARAM(100), LPARAM(0));
                return LRESULT(0);
            }
            if ctrl && !shift && vk == VK_A.0 {
                let _ = SendMessageW(
                    hwnd,
                    EM_SETSEL,
                    Some(WPARAM(0)),
                    Some(LPARAM(-1isize)),
                );
                return LRESULT(0);
            }
            if vk == VK_ESCAPE.0 {
                let _ = PostMessageW(Some(main_hwnd), WM_APP_SHORTCUT, WPARAM(101), LPARAM(0));
                return LRESULT(0);
            }
            if let Some(action) = ShortcutAction::match_key(vk, ctrl, shift) {
                let _ = PostMessageW(
                    Some(main_hwnd),
                    WM_APP_SHORTCUT,
                    WPARAM(action as usize),
                    LPARAM(0),
                );
                return LRESULT(0);
            }
        }
        WM_CHAR => {
            // Suppress system beep when pressing Enter, Escape, or Ctrl+Tab in a single-line EDIT control.
            if wparam.0 == '\r' as usize
                || wparam.0 == '\n' as usize
                || wparam.0 == 27
                || (wparam.0 == '\t' as usize && is_key_down(VK_CONTROL.0 as i32))
            {
                return LRESULT(0);
            }
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(omnibox_subclass_proc), OMNIBOX_SUBCLASS_ID);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, umsg, wparam, lparam)
}

unsafe extern "system" fn zoom_popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let cs = lparam.0 as *const CREATESTRUCTW;
            if !cs.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            }
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if ptr != 0 {
                let app = &*(ptr as *const AppWindow);
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                app.paint_zoom_popup(hdc);
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if ptr != 0 {
                let app = &*(ptr as *const AppWindow);
                let zone = app.zoom_popup_zone(lparam_x(lparam), lparam_y(lparam));
                if app.zoom_popup_hover.replace(zone) != zone {
                    let _ = InvalidateRect(Some(hwnd), None, true);
                }
                app.zoom_popup_mouse_over.set(true);
                app.note_zoom_popup_interaction();
                if !app.zoom_popup_tracking.replace(true) {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if ptr != 0 {
                let app = &*(ptr as *const AppWindow);
                app.zoom_popup_tracking.set(false);
                app.zoom_popup_mouse_over.set(false);
                if app.zoom_popup_hover.replace(-1) != -1 {
                    let _ = InvalidateRect(Some(hwnd), None, true);
                }
                app.note_zoom_popup_interaction();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if ptr != 0 && msg == WM_LBUTTONUP {
                let app = &*(ptr as *const AppWindow);
                let zone = app.zoom_popup_zone(lparam_x(lparam), lparam_y(lparam));
                if zone >= 0 {
                    app.handle_zoom_popup_click(zone);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if ptr != 0 {
                    let app = &*(ptr as *const AppWindow);
                    app.hide_zoom_popup();
                }
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = &*(ptr as *const AppWindow);

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            app.paint(hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            app.layout_chrome();
            app.invalidate_chrome();
            app.reposition_zoom_popup();
            LRESULT(0)
        }
        WM_MOVE => {
            let active = app.tabs.borrow().get(app.active_index.get()).cloned();
            if let Some(tab) = active {
                tab.notify_parent_window_position_changed();
            }
            app.reposition_zoom_popup();
            LRESULT(0)
        }
        WM_SETFOCUS => {
            // Keep keyboard focus on the omnibox if the user was editing it, otherwise WebView2.
            let focused = GetFocus();
            let omni_hwnd = app.controls.borrow().as_ref().map(|c| c.omnibox);
            if Some(focused) != omni_hwnd {
                let active = app.tabs.borrow().get(app.active_index.get()).cloned();
                if let Some(tab) = active {
                    tab.focus();
                }
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = lparam.0 as *mut MINMAXINFO;
            if !mmi.is_null() {
                let dpi = app.dpi.get();
                (*mmi).ptMinTrackSize = POINT {
                    x: scale_dpi(520, dpi),
                    y: scale_dpi(380, dpi),
                };
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = hiword(wparam.0) as u32;
            let rect = lparam.0 as *const RECT;
            app.handle_dpi_changed(new_dpi, rect);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetTextColor(hdc, COLOR_TEXT);
            SetBkColor(hdc, COLOR_OMNIBOX_BG);
            LRESULT(app.gdi.borrow().omnibox_brush.0 as isize)
        }
        WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetBkColor(hdc, COLOR_TOOLBAR);
            LRESULT(app.gdi.borrow().toolbar_brush.0 as isize)
        }
        WM_DRAWITEM => {
            let dis = lparam.0 as *const DRAWITEMSTRUCT;
            if !dis.is_null() && (*dis).CtlType == ODT_BUTTON {
                app.draw_owner_button(&*dis);
                return LRESULT(BOOL(1).0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let id = loword(wparam.0);
            let code = hiword(wparam.0) as u32;
            match (id, code) {
                (ID_BTN_BACK, BN_CLICKED) => {
                    let active = app.tabs.borrow().get(app.active_index.get()).cloned();
                    if let Some(tab) = active {
                        tab.go_back(&app.shared_state);
                    }
                    app.sync_chrome(true);
                }
                (ID_BTN_FORWARD, BN_CLICKED) => {
                    let active = app.tabs.borrow().get(app.active_index.get()).cloned();
                    if let Some(tab) = active {
                        tab.go_forward(&app.shared_state);
                    }
                    app.sync_chrome(true);
                }
                (ID_BTN_RELOAD, BN_CLICKED) => {
                    let active = app.tabs.borrow().get(app.active_index.get()).cloned();
                    if let Some(tab) = active {
                        tab.reload(&app.shared_state);
                    }
                }
                (ID_BTN_HOME, BN_CLICKED) => {
                    let active = app.tabs.borrow().get(app.active_index.get()).cloned();
                    if let Some(tab) = active {
                        tab.navigate("shield://home", &app.shared_state);
                        tab.focus();
                    }
                    app.sync_chrome(true);
                }
                (ID_BTN_SHIELD, BN_CLICKED) => {
                    app.open_shield_dialog();
                }
                (ID_BTN_PRIVATE, BN_CLICKED) => {
                    app.open_private_window();
                }
                (ID_BTN_SEARCH, BN_CLICKED) => {
                    app.open_search_engine_dialog();
                }
                (ID_BTN_MENU, BN_CLICKED) => {
                    app.open_settings_menu();
                }
                (ID_OMNIBOX, EN_SETFOCUS) => {
                    app.omnibox_focused.set(true);
                    app.invalidate_chrome();
                }
                (ID_OMNIBOX, EN_KILLFOCUS) => {
                    app.omnibox_focused.set(false);
                    app.invalidate_chrome();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            app.handle_mouse_move(lparam_x(lparam), lparam_y(lparam));
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            app.tracking_mouse.set(false);
            if app.hover_hit.get() != TabHit::None {
                app.hover_hit.set(TabHit::None);
                app.invalidate_chrome();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            app.hide_zoom_popup();
            app.handle_left_click(lparam_x(lparam), lparam_y(lparam));
            LRESULT(0)
        }
        WM_CONTEXTMENU => {
            let x = lparam_x(lparam);
            let y = lparam_y(lparam);
            app.handle_context_menu(x, y);
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            app.handle_middle_click(lparam_x(lparam), lparam_y(lparam));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let ctrl = is_key_down(VK_CONTROL.0 as i32);
            if ctrl {
                let delta = hiword(wparam.0) as i16;
                let action = if delta > 0 {
                    ShortcutAction::ZoomIn
                } else if delta < 0 {
                    ShortcutAction::ZoomOut
                } else {
                    return LRESULT(0);
                };
                app.handle_shortcut(action);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                app.hide_zoom_popup();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_SYNC_CHROME => {
            app.sync_chrome(false);
            LRESULT(0)
        }
        WM_APP_SEARCH_ENGINE_CHANGED => {
            if let Some(mgr) = app.manager.upgrade() {
                mgr.sync_all_windows();
            } else {
                app.sync_chrome(false);
            }
            LRESULT(0)
        }
        WM_APP_NEW_WINDOW => {
            app.drain_pending_new_windows();
            LRESULT(0)
        }
        WM_APP_ZOOM_CHANGED => {
            let tab_id = wparam.0 as u64;
            let percent = lparam.0 as i32;
            if app.zoom_popup_silent_tab.get() == Some(tab_id) {
                app.zoom_popup_silent_tab.set(None);
                return LRESULT(0);
            }
            let active_id = app.tabs.borrow().get(app.active_index.get()).map(|t| t.id);
            if active_id == Some(tab_id) {
                app.note_tab_activity(app.active_index.get());
                app.show_zoom_popup(percent);
            }
            LRESULT(0)
        }
        WM_APP_ZOOM_HIDE => {
            app.hide_zoom_popup();
            LRESULT(0)
        }
        WM_APP_SHORTCUT => {
            match wparam.0 {
                100 => app.submit_omnibox(),
                101 => app.restore_omnibox_from_active_tab(),
                other => {
                    if let Some(action) = ShortcutAction::from_wparam(other) {
                        app.handle_shortcut(action);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == SMOKE_TIMER_ID {
                app.emit_smoke_result_and_exit();
                return LRESULT(0);
            }
            if wparam.0 == AUTO_SLEEP_TIMER_ID {
                app.check_auto_sleep();
                return LRESULT(0);
            }
            if wparam.0 == ZOOM_POPUP_TIMER_ID {
                app.check_zoom_popup_timeout();
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            app.on_destroy();
            LRESULT(0)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Rc::from_raw(ptr as *const AppWindow));
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
