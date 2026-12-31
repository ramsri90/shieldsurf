use std::cell::Cell;
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::{Arc, RwLock};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, HBRUSH, HDC, HFONT, HGDIOBJ, SetBkColor,
    SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, FOS_FILEMUSTEXIST, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, LoadCursorW, PostMessageW,
    RegisterClassExW, SendMessageW, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
    TranslateMessage, BM_GETCHECK,
    BM_SETCHECK, BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW,
    CW_USEDEFAULT, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, GWLP_USERDATA,
    HMENU, IDC_ARROW,
    LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, MSG, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WNDCLASSEXW, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_SETFONT, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_GROUP, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::adblock_engine::download_filter_list;
use crate::app_core::rebuild_and_persist_engine;
use crate::config::SearchEngine;
use crate::ipc::SharedShieldState;
use crate::win::runtime::wide_null;
use crate::win::webview::WM_APP_SEARCH_ENGINE_CHANGED;

const SHIELD_DLG_CLASS: &str = "ShieldSurfShieldDialog";
const LISTS_DLG_CLASS: &str = "ShieldSurfListsDialog";
const SEARCH_DLG_CLASS: &str = "ShieldSurfSearchEngineDialog";

const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

const DLG_BG: COLORREF = rgb(0x14, 0x1b, 0x29);
const DLG_INPUT_BG: COLORREF = rgb(0x0f, 0x17, 0x2a);
const DLG_TEXT: COLORREF = rgb(0xe5, 0xe7, 0xeb);

fn scale(v: i32, dpi: u32) -> i32 {
    if dpi == 0 {
        v
    } else {
        ((v as i64 * dpi as i64) + 48) as i32 / 96
    }
}

fn make_font(dpi: u32, pt: i32, bold: bool) -> HFONT {
    let h = -((pt * dpi as i32) / 72).max(10);
    let face = wide_null("Segoe UI");
    unsafe {
        CreateFontW(
            h,
            0,
            0,
            0,
            if bold { FW_SEMIBOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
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
}

fn read_text(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn set_text(hwnd: HWND, s: &str) {
    let w = wide_null(s);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR::from_raw(w.as_ptr()));
    }
}

fn get_checked(hwnd: HWND) -> bool {
    unsafe { SendMessageW(hwnd, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 as usize == BST_CHECKED }
}

fn set_checked(hwnd: HWND, checked: bool) {
    let val = if checked { BST_CHECKED } else { BST_UNCHECKED };
    unsafe {
        let _ = SendMessageW(hwnd, BM_SETCHECK, Some(WPARAM(val)), Some(LPARAM(0)));
    }
}

fn register_dlg_class(class_name: &str, wnd_proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT, bg_brush: HBRUSH) -> Result<HINSTANCE, String> {
    let hmodule = unsafe { GetModuleHandleW(None) }.map_err(|e| e.message())?;
    let hinstance = HINSTANCE::from(hmodule);
    let cls_w = wide_null(class_name);
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: Default::default(),
        hCursor: cursor,
        hbrBackground: bg_brush,
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls_w.as_ptr()),
        hIconSm: Default::default(),
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = windows::core::Error::from_win32();
        if err.code().0 as u32 != 0x8007_0582 {
            return Err(format!("RegisterClassExW failed: {}", err.message()));
        }
    }
    Ok(hinstance)
}

fn create_child(
    hinstance: HINSTANCE,
    parent: HWND,
    class: &str,
    text: &str,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: u16,
    font: HFONT,
) -> HWND {
    let cls_w = wide_null(class);
    let txt_w = wide_null(text);
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR::from_raw(cls_w.as_ptr()),
            PCWSTR::from_raw(txt_w.as_ptr()),
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as usize as *mut c_void)),
            Some(hinstance),
            None,
        )
    }
    .unwrap_or_default();
    if !hwnd.0.is_null() && !font.is_invalid() {
        unsafe {
            let _ = SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
    }
    hwnd
}

fn enable_dark_title(hwnd: HWND) {
    let dark: i32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
    }
}

fn run_modal_loop(parent: HWND, dlg: HWND) {
    unsafe {
        let _ = EnableWindow(parent, false);
        let _ = ShowWindow(dlg, SW_SHOW);
    }
    let mut msg = MSG::default();
    loop {
        let res = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if res.0 <= 0 {
            break;
        }
        if msg.message == WM_DESTROY && msg.hwnd == dlg {
            unsafe {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(dlg)) }.as_bool() {
            break;
        }
    }
    unsafe {
        let _ = EnableWindow(parent, true);
        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(parent);
    }
}

fn search_engine_summary(
    shared_state: &Arc<RwLock<SharedShieldState>>,
) -> (SearchEngine, SearchEngine, String) {
    let (normal, private) = shared_state
        .read()
        .map(|g| (g.config.search_engine, g.config.private_search_engine))
        .unwrap_or_default();
    let summary = format!(
        "Normal tabs: {}  |  Private tabs: {}",
        normal.label(),
        private.label()
    );
    (normal, private, summary)
}

fn save_search_engine(
    parent: HWND,
    shared_state: &Arc<RwLock<SharedShieldState>>,
    normal: SearchEngine,
    private: SearchEngine,
) -> String {
    if let Ok(mut w) = shared_state.write() {
        w.config.search_engine = normal;
        w.config.private_search_engine = private;
        let _ = w.config.save();
    }
    unsafe {
        let _ = PostMessageW(Some(parent), WM_APP_SEARCH_ENGINE_CHANGED, WPARAM(0), LPARAM(0));
    }
    format!(
        "Normal tabs: {}  |  Private tabs: {}",
        normal.label(),
        private.label()
    )
}

// ============================================================================
// Search Engine Dialog (Normal / Private Tabs)
// ============================================================================

const ID_SEARCH_NORMAL_BRAVE: u16 = 401;
const ID_SEARCH_NORMAL_DDG: u16 = 402;
const ID_SEARCH_PRIV_BRAVE: u16 = 403;
const ID_SEARCH_PRIV_DDG: u16 = 404;
const ID_SEARCH_STATUS: u16 = 405;
const ID_SEARCH_CLOSE: u16 = 406;

struct SearchDlgState {
    hwnd: HWND,
    parent: HWND,
    shared_state: Arc<RwLock<SharedShieldState>>,
    normal_brave: HWND,
    normal_ddg: HWND,
    priv_brave: HWND,
    priv_ddg: HWND,
    status_label: HWND,
    bg_brush: HBRUSH,
    font: HFONT,
    bold_font: HFONT,
}

impl Drop for SearchDlgState {
    fn drop(&mut self) {
        unsafe {
            if !self.bg_brush.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.bg_brush));
            }
            if !self.font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.font));
            }
            if !self.bold_font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.bold_font));
            }
        }
    }
}

/// Opens the Search Engine popover/dialog with only Brave Search and DuckDuckGo.
pub fn show_search_engine_dialog(
    parent: HWND,
    shared_state: Arc<RwLock<SharedShieldState>>,
) {
    let bg_brush = unsafe { CreateSolidBrush(DLG_BG) };
    let Ok(hinstance) = register_dlg_class(SEARCH_DLG_CLASS, search_dlg_proc, bg_brush) else {
        unsafe {
            let _ = DeleteObject(HGDIOBJ::from(bg_brush));
        }
        return;
    };

    let dpi = unsafe { GetDpiForWindow(parent) }.max(96);
    let w = scale(400, dpi);
    let h = scale(310, dpi);
    let cls_w = wide_null(SEARCH_DLG_CLASS);
    let title_w = wide_null("Search Engine — ShieldSurf");
    let dlg = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR::from_raw(cls_w.as_ptr()),
            PCWSTR::from_raw(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            w,
            h,
            Some(parent),
            None,
            Some(hinstance),
            None,
        )
    }
    .unwrap_or_default();
    if dlg.0.is_null() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ::from(bg_brush));
        }
        return;
    }
    enable_dark_title(dlg);

    let font = make_font(dpi, 10, false);
    let bold_font = make_font(dpi, 10, true);
    let pad = scale(16, dpi);
    let cw = w - pad * 2 - scale(16, dpi);
    let mut y = pad;

    create_child(
        hinstance, dlg, "STATIC", "Normal Tab Search Engine",
        WINDOW_STYLE(0), WINDOW_EX_STYLE(0),
        pad, y, cw, scale(20, dpi), 0, bold_font,
    );
    y += scale(24, dpi);

    let row_h = scale(24, dpi);
    let normal_brave = create_child(
        hinstance, dlg, "BUTTON", "Brave Search",
        WINDOW_STYLE((BS_AUTORADIOBUTTON as u32) | WS_GROUP.0) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad + scale(8, dpi), y, cw - scale(8, dpi), row_h, ID_SEARCH_NORMAL_BRAVE, font,
    );
    y += row_h;
    let normal_ddg = create_child(
        hinstance, dlg, "BUTTON", "DuckDuckGo",
        WINDOW_STYLE(BS_AUTORADIOBUTTON as u32) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad + scale(8, dpi), y, cw - scale(8, dpi), row_h, ID_SEARCH_NORMAL_DDG, font,
    );
    y += row_h + scale(14, dpi);

    create_child(
        hinstance, dlg, "STATIC", "Private Tab Search Engine",
        WINDOW_STYLE(0), WINDOW_EX_STYLE(0),
        pad, y, cw, scale(20, dpi), 0, bold_font,
    );
    y += scale(24, dpi);

    let priv_brave = create_child(
        hinstance, dlg, "BUTTON", "Brave Search",
        WINDOW_STYLE((BS_AUTORADIOBUTTON as u32) | WS_GROUP.0) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad + scale(8, dpi), y, cw - scale(8, dpi), row_h, ID_SEARCH_PRIV_BRAVE, font,
    );
    y += row_h;
    let priv_ddg = create_child(
        hinstance, dlg, "BUTTON", "DuckDuckGo",
        WINDOW_STYLE(BS_AUTORADIOBUTTON as u32) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad + scale(8, dpi), y, cw - scale(8, dpi), row_h, ID_SEARCH_PRIV_DDG, font,
    );
    y += row_h + scale(14, dpi);

    let (normal, private, summary) = search_engine_summary(&shared_state);
    set_checked(normal_brave, normal == SearchEngine::BraveSearch);
    set_checked(normal_ddg, normal == SearchEngine::DuckDuckGo);
    set_checked(priv_brave, private == SearchEngine::BraveSearch);
    set_checked(priv_ddg, private == SearchEngine::DuckDuckGo);

    let status_label = create_child(
        hinstance, dlg, "STATIC", &summary,
        WINDOW_STYLE(0), WINDOW_EX_STYLE(0),
        pad, y, cw, scale(20, dpi), ID_SEARCH_STATUS, font,
    );
    y += scale(30, dpi);

    create_child(
        hinstance, dlg, "BUTTON", "Close",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        w - pad - scale(90, dpi) - scale(8, dpi), y, scale(90, dpi), scale(28, dpi),
        ID_SEARCH_CLOSE, bold_font,
    );

    let state = Rc::new(SearchDlgState {
        hwnd: dlg,
        parent,
        shared_state,
        normal_brave,
        normal_ddg,
        priv_brave,
        priv_ddg,
        status_label,
        bg_brush,
        font,
        bold_font,
    });
    let raw = Rc::into_raw(Rc::clone(&state)) as isize;
    unsafe { SetWindowLongPtrW(dlg, GWLP_USERDATA, raw) };

    run_modal_loop(parent, dlg);
}

unsafe extern "system" fn search_dlg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &*(ptr as *const SearchDlgState);
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetTextColor(hdc, DLG_TEXT);
            SetBkColor(hdc, DLG_BG);
            LRESULT(st.bg_brush.0 as isize)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            let (normal_sel, private_sel) = match id {
                ID_SEARCH_NORMAL_BRAVE => (Some(SearchEngine::BraveSearch), None),
                ID_SEARCH_NORMAL_DDG => (Some(SearchEngine::DuckDuckGo), None),
                ID_SEARCH_PRIV_BRAVE => (None, Some(SearchEngine::BraveSearch)),
                ID_SEARCH_PRIV_DDG => (None, Some(SearchEngine::DuckDuckGo)),
                ID_SEARCH_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                _ => return LRESULT(0),
            };
            let (cur_normal, cur_private) = {
                let g = st.shared_state.read().unwrap();
                (g.config.search_engine, g.config.private_search_engine)
            };
            let text = save_search_engine(
                st.parent,
                &st.shared_state,
                normal_sel.unwrap_or(cur_normal),
                private_sel.unwrap_or(cur_private),
            );
            set_text(st.status_label, &text);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Rc::from_raw(ptr as *const SearchDlgState));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ============================================================================
// Shields Dialog
// ============================================================================

#[derive(Debug, Default, Clone, Copy)]
pub struct ShieldDialogOutcome {
    pub reload_tab: bool,
    pub start_picker: bool,
    pub open_filter_lists: bool,
}

const ID_SHIELD_SITE: u16 = 201;
const ID_SHIELD_3P_SCRIPTS: u16 = 202;
const ID_SHIELD_REMOTE_FONTS: u16 = 203;
const ID_SHIELD_COSMETIC: u16 = 204;
const ID_SHIELD_STRIP: u16 = 205;
const ID_SHIELD_HTTPS: u16 = 206;
const ID_SHIELD_GPC: u16 = 207;
const ID_SHIELD_PICKER: u16 = 208;
const ID_SHIELD_LISTS: u16 = 209;
const ID_SHIELD_APPLY: u16 = 210;
const ID_SHIELD_CLOSE: u16 = 211;

struct ShieldDlgState {
    hwnd: HWND,
    host: Option<String>,
    shared_state: Arc<RwLock<SharedShieldState>>,
    chk_site: HWND,
    chk_3p_scripts: HWND,
    chk_fonts: HWND,
    chk_cosmetic: HWND,
    chk_strip: HWND,
    chk_https: HWND,
    chk_gpc: HWND,
    bg_brush: HBRUSH,
    input_brush: HBRUSH,
    font: HFONT,
    bold_font: HFONT,
    outcome: Cell<ShieldDialogOutcome>,
}

impl Drop for ShieldDlgState {
    fn drop(&mut self) {
        unsafe {
            if !self.bg_brush.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.bg_brush));
            }
            if !self.input_brush.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.input_brush));
            }
            if !self.font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.font));
            }
            if !self.bold_font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.bold_font));
            }
        }
    }
}

pub fn show_shield_dialog(
    parent: HWND,
    tab_id: u64,
    host: Option<String>,
    shared_state: Arc<RwLock<SharedShieldState>>,
) -> ShieldDialogOutcome {
    let bg_brush = unsafe { CreateSolidBrush(DLG_BG) };
    let input_brush = unsafe { CreateSolidBrush(DLG_INPUT_BG) };
    let Ok(hinstance) = register_dlg_class(SHIELD_DLG_CLASS, shield_dlg_proc, bg_brush) else {
        unsafe {
            let _ = DeleteObject(HGDIOBJ::from(bg_brush));
            let _ = DeleteObject(HGDIOBJ::from(input_brush));
        }
        return ShieldDialogOutcome::default();
    };

    let dpi = unsafe { GetDpiForWindow(parent) }.max(96);
    let w = scale(460, dpi);
    let h = scale(520, dpi);
    let cls_w = wide_null(SHIELD_DLG_CLASS);
    let title_w = wide_null("ShieldSurf Shields");
    let dlg = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR::from_raw(cls_w.as_ptr()),
            PCWSTR::from_raw(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            w,
            h,
            Some(parent),
            None,
            Some(hinstance),
            None,
        )
    }
    .unwrap_or_default();
    if dlg.0.is_null() {
        return ShieldDialogOutcome::default();
    }
    enable_dark_title(dlg);

    let font = make_font(dpi, 10, false);
    let bold_font = make_font(dpi, 10, true);
    let pad = scale(14, dpi);
    let cw = w - pad * 2 - scale(16, dpi);

    let (site_on, p3_scripts, fonts, cosmetic, strip, https, gpc, page_stats, total_rules) =
        match shared_state.read() {
            Ok(g) => (
                g.config.is_shields_enabled_for(host.as_deref()),
                g.config.block_third_party_scripts,
                g.config.block_remote_fonts,
                g.config.cosmetic_filtering_enabled,
                g.config.strip_tracking_params,
                g.config.upgrade_https,
                g.config.send_gpc_dnt,
                g.blocked_for_page(tab_id),
                g.engine.active_rules_count,
            ),
            Err(_) => (true, false, false, true, true, false, true, Default::default(), 0),
        };

    let host_label = host
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("Global");
    let header_txt = format!(
        "Site: {host_label}  |  Blocked on page: {}  |  Active rules: {total_rules}",
        page_stats.blocked_count
    );
    let mut y = pad;
    create_child(
        hinstance,
        dlg,
        "STATIC",
        &header_txt,
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        pad,
        y,
        cw,
        scale(22, dpi),
        0,
        bold_font,
    );
    y += scale(28, dpi);

    let row_h = scale(24, dpi);
    let site_chk_label = if let Some(hname) = host.as_deref().filter(|s| !s.is_empty()) {
        format!("Shields Enabled for {hname}")
    } else {
        "Shields Enabled Globally".to_string()
    };
    let chk_site = create_child(
        hinstance, dlg, "BUTTON", &site_chk_label,
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, row_h, ID_SHIELD_SITE, font,
    );
    set_checked(chk_site, site_on);
    y += row_h + scale(2, dpi);

    let chk_3p_scripts = create_child(
        hinstance, dlg, "BUTTON", "Block 3rd-Party Scripts (uBO Medium Mode)",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, row_h, ID_SHIELD_3P_SCRIPTS, font,
    );
    set_checked(chk_3p_scripts, p3_scripts);
    y += row_h + scale(2, dpi);

    let chk_fonts = create_child(
        hinstance, dlg, "BUTTON", "Block Remote Fonts (3rd-Party)",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, row_h, ID_SHIELD_REMOTE_FONTS, font,
    );
    set_checked(chk_fonts, fonts);
    y += row_h + scale(2, dpi);

    let chk_cosmetic = create_child(
        hinstance, dlg, "BUTTON", "Cosmetic & Procedural Filtering (+js, :has-text, :remove)",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, row_h, ID_SHIELD_COSMETIC, font,
    );
    set_checked(chk_cosmetic, cosmetic);
    y += row_h + scale(2, dpi);

    let chk_strip = create_child(
        hinstance, dlg, "BUTTON", "Strip Tracking Query Parameters (utm_*, fbclid, ...)",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, row_h, ID_SHIELD_STRIP, font,
    );
    set_checked(chk_strip, strip);
    y += row_h + scale(2, dpi);

    let chk_https = create_child(
        hinstance, dlg, "BUTTON", "Upgrade HTTP Requests to HTTPS",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, row_h, ID_SHIELD_HTTPS, font,
    );
    set_checked(chk_https, https);
    y += row_h + scale(2, dpi);

    let chk_gpc = create_child(
        hinstance, dlg, "BUTTON", "Send Sec-GPC: 1 & DNT: 1 Headers",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, row_h, ID_SHIELD_GPC, font,
    );
    set_checked(chk_gpc, gpc);
    y += row_h + scale(8, dpi);

    let btn_h = scale(28, dpi);
    let half_w = (cw - scale(8, dpi)) / 2;
    create_child(
        hinstance, dlg, "BUTTON", "Block Element on Page (uBO Picker)",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, half_w, btn_h, ID_SHIELD_PICKER, font,
    );
    create_child(
        hinstance, dlg, "BUTTON", "Filter Lists & Settings...",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad + half_w + scale(8, dpi), y, half_w, btn_h, ID_SHIELD_LISTS, font,
    );
    y += btn_h + scale(10, dpi);

    create_child(
        hinstance, dlg, "STATIC", "Recently Blocked Requests:",
        WINDOW_STYLE(0), WINDOW_EX_STYLE(0),
        pad, y, cw, scale(18, dpi), 0, bold_font,
    );
    y += scale(22, dpi);

    let lb_h = scale(140, dpi);
    let lb = create_child(
        hinstance, dlg, "LISTBOX", "",
        WS_BORDER | WS_VSCROLL | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, lb_h, 0, font,
    );
    for item in &page_stats.recent_blocked {
        let line = format!("[{}] {} ({})", item.resource_type, item.url, item.filter);
        let lw = wide_null(&line);
        unsafe {
            let _ = SendMessageW(lb, LB_ADDSTRING, Some(WPARAM(0)), Some(LPARAM(lw.as_ptr() as isize)));
        }
    }
    y += lb_h + scale(10, dpi);

    create_child(
        hinstance, dlg, "BUTTON", "Save & Reload Page",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, half_w, btn_h, ID_SHIELD_APPLY, bold_font,
    );
    create_child(
        hinstance, dlg, "BUTTON", "Close",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad + half_w + scale(8, dpi), y, half_w, btn_h, ID_SHIELD_CLOSE, font,
    );

    let state = Rc::new(ShieldDlgState {
        hwnd: dlg,
        host,
        shared_state,
        chk_site,
        chk_3p_scripts,
        chk_fonts,
        chk_cosmetic,
        chk_strip,
        chk_https,
        chk_gpc,
        bg_brush,
        input_brush,
        font,
        bold_font,
        outcome: Cell::new(ShieldDialogOutcome::default()),
    });
    let raw = Rc::into_raw(Rc::clone(&state)) as isize;
    unsafe { SetWindowLongPtrW(dlg, GWLP_USERDATA, raw) };

    run_modal_loop(parent, dlg);
    state.outcome.get()
}

impl ShieldDlgState {
    fn save_toggles(&self) {
        if let Ok(mut w) = self.shared_state.write() {
            let site_on = get_checked(self.chk_site);
            if let Some(h) = self.host.as_deref().filter(|s| !s.is_empty()) {
                let key = h.to_ascii_lowercase();
                if site_on {
                    w.config.disabled_shields_hosts.remove(&key);
                } else {
                    w.config.disabled_shields_hosts.insert(key);
                }
            } else {
                w.config.shields_global_enabled = site_on;
            }
            w.config.block_third_party_scripts = get_checked(self.chk_3p_scripts);
            w.config.block_remote_fonts = get_checked(self.chk_fonts);
            w.config.cosmetic_filtering_enabled = get_checked(self.chk_cosmetic);
            w.config.strip_tracking_params = get_checked(self.chk_strip);
            w.config.upgrade_https = get_checked(self.chk_https);
            w.config.send_gpc_dnt = get_checked(self.chk_gpc);
            let _ = w.config.save();
            if let Ok(mut cache) = w.cosmetic_cache.lock() {
                cache.clear();
            }
        }
    }
}

unsafe extern "system" fn shield_dlg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &*(ptr as *const ShieldDlgState);
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetTextColor(hdc, DLG_TEXT);
            SetBkColor(hdc, DLG_BG);
            LRESULT(st.bg_brush.0 as isize)
        }
        WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetTextColor(hdc, DLG_TEXT);
            SetBkColor(hdc, DLG_INPUT_BG);
            LRESULT(st.input_brush.0 as isize)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            match id {
                ID_SHIELD_PICKER => {
                    st.save_toggles();
                    st.outcome.set(ShieldDialogOutcome {
                        reload_tab: false,
                        start_picker: true,
                        open_filter_lists: false,
                    });
                    let _ = DestroyWindow(hwnd);
                }
                ID_SHIELD_LISTS => {
                    st.save_toggles();
                    st.outcome.set(ShieldDialogOutcome {
                        reload_tab: false,
                        start_picker: false,
                        open_filter_lists: true,
                    });
                    let _ = DestroyWindow(hwnd);
                }
                ID_SHIELD_APPLY => {
                    st.save_toggles();
                    st.outcome.set(ShieldDialogOutcome {
                        reload_tab: true,
                        start_picker: false,
                        open_filter_lists: false,
                    });
                    let _ = DestroyWindow(hwnd);
                }
                ID_SHIELD_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Rc::from_raw(ptr as *const ShieldDlgState));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ============================================================================
// Filter Lists & Custom Rules Dialog
// ============================================================================

const ID_LISTS_BOX: u16 = 301;
const ID_LISTS_TOGGLE: u16 = 302;
const ID_LISTS_UPDATE: u16 = 303;
const ID_LISTS_CUSTOM: u16 = 304;
const ID_LISTS_IMPORT: u16 = 305;
const ID_LISTS_APPLY: u16 = 306;
const ID_LISTS_CLOSE: u16 = 307;
const ID_LISTS_NORMAL_BRAVE: u16 = 308;
const ID_LISTS_NORMAL_DDG: u16 = 309;
const ID_LISTS_PRIV_BRAVE: u16 = 310;
const ID_LISTS_PRIV_DDG: u16 = 311;

struct ListsDlgState {
    hwnd: HWND,
    parent: HWND,
    shared_state: Arc<RwLock<SharedShieldState>>,
    listbox: HWND,
    custom_edit: HWND,
    status_label: HWND,
    normal_brave: HWND,
    normal_ddg: HWND,
    priv_brave: HWND,
    priv_ddg: HWND,
    bg_brush: HBRUSH,
    input_brush: HBRUSH,
    font: HFONT,
    bold_font: HFONT,
    changed: Cell<bool>,
}

impl Drop for ListsDlgState {
    fn drop(&mut self) {
        unsafe {
            if !self.bg_brush.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.bg_brush));
            }
            if !self.input_brush.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.input_brush));
            }
            if !self.font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.font));
            }
            if !self.bold_font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ::from(self.bold_font));
            }
        }
    }
}

impl ListsDlgState {
    fn refresh_list_box(&self) {
        unsafe {
            let _ = SendMessageW(self.listbox, LB_RESETCONTENT, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        if let Ok(g) = self.shared_state.read() {
            for list in &g.config.filter_lists {
                let tag = if list.enabled { "[ON]" } else { "[OFF]" };
                let upd = list.last_updated.as_deref().unwrap_or("offline/baseline");
                let line = format!("{tag} {} ({} rules) — {upd}", list.name, list.rule_count);
                let lw = wide_null(&line);
                unsafe {
                    let _ = SendMessageW(
                        self.listbox,
                        LB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(lw.as_ptr() as isize)),
                    );
                }
            }
            set_text(
                self.status_label,
                &format!("Active engine rules: {}", g.engine.active_rules_count),
            );
        }
    }
}

/// Opens the Filter Lists & Custom Rules dialog. Returns `true` if the engine/rules changed.
pub fn show_filter_lists_dialog(parent: HWND, shared_state: Arc<RwLock<SharedShieldState>>) -> bool {
    let bg_brush = unsafe { CreateSolidBrush(DLG_BG) };
    let input_brush = unsafe { CreateSolidBrush(DLG_INPUT_BG) };
    let Ok(hinstance) = register_dlg_class(LISTS_DLG_CLASS, lists_dlg_proc, bg_brush) else {
        unsafe {
            let _ = DeleteObject(HGDIOBJ::from(bg_brush));
            let _ = DeleteObject(HGDIOBJ::from(input_brush));
        }
        return false;
    };

    let dpi = unsafe { GetDpiForWindow(parent) }.max(96);
    let w = scale(580, dpi);
    let h = scale(690, dpi);
    let cls_w = wide_null(LISTS_DLG_CLASS);
    let title_w = wide_null("Filter Lists, Search Engine & Custom Rules — ShieldSurf");
    let dlg = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR::from_raw(cls_w.as_ptr()),
            PCWSTR::from_raw(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            w,
            h,
            Some(parent),
            None,
            Some(hinstance),
            None,
        )
    }
    .unwrap_or_default();
    if dlg.0.is_null() {
        return false;
    }
    enable_dark_title(dlg);

    let font = make_font(dpi, 10, false);
    let bold_font = make_font(dpi, 10, true);
    let pad = scale(14, dpi);
    let cw = w - pad * 2 - scale(16, dpi);
    let mut y = pad;

    // Personal search engine selection (normal + private tabs), matching the Linux baseline.
    create_child(
        hinstance, dlg, "STATIC", "Search Engine (Normal / Private Tabs)",
        WINDOW_STYLE(0), WINDOW_EX_STYLE(0),
        pad, y, cw, scale(20, dpi), 0, bold_font,
    );
    y += scale(24, dpi);

    let radio_w = (cw - scale(12, dpi)) / 2;
    let radio_h = scale(22, dpi);
    let normal_brave = create_child(
        hinstance, dlg, "BUTTON", "Normal: Brave Search",
        WINDOW_STYLE((BS_AUTORADIOBUTTON as u32) | WS_GROUP.0) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad, y, radio_w, radio_h, ID_LISTS_NORMAL_BRAVE, font,
    );
    let priv_brave = create_child(
        hinstance, dlg, "BUTTON", "Private: Brave Search",
        WINDOW_STYLE((BS_AUTORADIOBUTTON as u32) | WS_GROUP.0) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad + radio_w + scale(12, dpi), y, radio_w, radio_h, ID_LISTS_PRIV_BRAVE, font,
    );
    y += radio_h;
    let normal_ddg = create_child(
        hinstance, dlg, "BUTTON", "Normal: DuckDuckGo",
        WINDOW_STYLE(BS_AUTORADIOBUTTON as u32) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad, y, radio_w, radio_h, ID_LISTS_NORMAL_DDG, font,
    );
    let priv_ddg = create_child(
        hinstance, dlg, "BUTTON", "Private: DuckDuckGo",
        WINDOW_STYLE(BS_AUTORADIOBUTTON as u32) | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad + radio_w + scale(12, dpi), y, radio_w, radio_h, ID_LISTS_PRIV_DDG, font,
    );
    y += radio_h + scale(12, dpi);

    let (eng_normal, eng_private, _) = search_engine_summary(&shared_state);
    set_checked(normal_brave, eng_normal == SearchEngine::BraveSearch);
    set_checked(normal_ddg, eng_normal == SearchEngine::DuckDuckGo);
    set_checked(priv_brave, eng_private == SearchEngine::BraveSearch);
    set_checked(priv_ddg, eng_private == SearchEngine::DuckDuckGo);

    let status_label = create_child(
        hinstance, dlg, "STATIC", "Active engine rules: ...",
        WINDOW_STYLE(0), WINDOW_EX_STYLE(0),
        pad, y, cw, scale(20, dpi), 0, bold_font,
    );
    y += scale(24, dpi);

    let lb_h = scale(150, dpi);
    let listbox = create_child(
        hinstance, dlg, "LISTBOX", "",
        WS_BORDER | WS_VSCROLL | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, cw, lb_h, ID_LISTS_BOX, font,
    );
    y += lb_h + scale(8, dpi);

    let btn_h = scale(28, dpi);
    let half_w = (cw - scale(8, dpi)) / 2;
    create_child(
        hinstance, dlg, "BUTTON", "Toggle Enable / Disable Selected",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, half_w, btn_h, ID_LISTS_TOGGLE, font,
    );
    create_child(
        hinstance, dlg, "BUTTON", "Download / Update Full Lists",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad + half_w + scale(8, dpi), y, half_w, btn_h, ID_LISTS_UPDATE, bold_font,
    );
    y += btn_h + scale(12, dpi);

    create_child(
        hinstance, dlg, "STATIC", "Custom uBlock Origin Rules (one per line):",
        WINDOW_STYLE(0), WINDOW_EX_STYLE(0),
        pad, y, cw, scale(18, dpi), 0, bold_font,
    );
    y += scale(22, dpi);

    let edit_h = scale(180, dpi);
    let custom_text = shared_state
        .read()
        .map(|g| g.config.custom_rules.join("\r\n"))
        .unwrap_or_default();
    let custom_edit = create_child(
        hinstance, dlg, "EDIT", &custom_text,
        WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL | ES_WANTRETURN) as u32)
            | WS_BORDER | WS_VSCROLL | WS_TABSTOP,
        WINDOW_EX_STYLE(0),
        pad, y, cw, edit_h, ID_LISTS_CUSTOM, font,
    );
    y += edit_h + scale(10, dpi);

    let third_w = (cw - scale(16, dpi)) / 3;
    create_child(
        hinstance, dlg, "BUTTON", "Import uBlock .txt...",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad, y, third_w, btn_h, ID_LISTS_IMPORT, font,
    );
    create_child(
        hinstance, dlg, "BUTTON", "Apply & Rebuild",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad + third_w + scale(8, dpi), y, third_w, btn_h, ID_LISTS_APPLY, bold_font,
    );
    create_child(
        hinstance, dlg, "BUTTON", "Close",
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP, WINDOW_EX_STYLE(0),
        pad + (third_w + scale(8, dpi)) * 2, y, third_w, btn_h, ID_LISTS_CLOSE, font,
    );

    let state = Rc::new(ListsDlgState {
        hwnd: dlg,
        parent,
        shared_state,
        listbox,
        custom_edit,
        status_label,
        normal_brave,
        normal_ddg,
        priv_brave,
        priv_ddg,
        bg_brush,
        input_brush,
        font,
        bold_font,
        changed: Cell::new(false),
    });
    state.refresh_list_box();
    let raw = Rc::into_raw(Rc::clone(&state)) as isize;
    unsafe { SetWindowLongPtrW(dlg, GWLP_USERDATA, raw) };

    run_modal_loop(parent, dlg);
    state.changed.get()
}

/// Parse uBlock Origin `.txt` filter-list content into a vector of rules.
/// Blank lines and comment lines (starting with `!`) are skipped.
pub fn parse_txt_import_rules(raw: &str) -> Vec<String> {
    raw.lines()
        .map(|l| l.trim().to_string())
        .filter(|t| !t.is_empty() && !t.starts_with('!'))
        .collect()
}

fn pick_txt_file(owner: HWND) -> Option<std::path::PathBuf> {
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let mut opts = unsafe { dialog.GetOptions() }.ok()?;
    opts |= FOS_FILEMUSTEXIST;
    let _ = unsafe { dialog.SetOptions(opts) };

    let name_w = wide_null("uBlock Filter Lists (*.txt)");
    let spec_w = wide_null("*.txt");
    let filters = [COMDLG_FILTERSPEC {
        pszName: PCWSTR::from_raw(name_w.as_ptr()),
        pszSpec: PCWSTR::from_raw(spec_w.as_ptr()),
    }];
    let _ = unsafe { dialog.SetFileTypes(&filters) };

    if unsafe { dialog.Show(Some(owner)) }.is_err() {
        return None;
    }
    let item: IShellItem = unsafe { dialog.GetResult() }.ok()?;
    let pw: PWSTR = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
    let path_str = unsafe { pw.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(pw.0 as *const c_void)) };
    path_str.map(std::path::PathBuf::from)
}

unsafe extern "system" fn lists_dlg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &*(ptr as *const ListsDlgState);
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetTextColor(hdc, DLG_TEXT);
            SetBkColor(hdc, DLG_BG);
            LRESULT(st.bg_brush.0 as isize)
        }
        WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetTextColor(hdc, DLG_TEXT);
            SetBkColor(hdc, DLG_INPUT_BG);
            LRESULT(st.input_brush.0 as isize)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            match id {
                ID_LISTS_TOGGLE => {
                    let sel = SendMessageW(st.listbox, LB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0;
                    if sel >= 0 {
                        if let Ok(mut w) = st.shared_state.write() {
                            if let Some(item) = w.config.filter_lists.get_mut(sel as usize) {
                                item.enabled = !item.enabled;
                            }
                            let _ = w.config.save();
                            let _ = rebuild_and_persist_engine(&mut w);
                        }
                        st.changed.set(true);
                        st.refresh_list_box();
                    }
                }
                ID_LISTS_UPDATE => {
                    set_text(st.status_label, "Downloading enabled filter lists...");
                    let lists = st
                        .shared_state
                        .read()
                        .map(|g| g.config.filter_lists.clone())
                        .unwrap_or_default();
                    let mut ok_count = 0usize;
                    let mut err_count = 0usize;
                    let mut updates: Vec<(String, usize)> = Vec::new();
                    for list in lists.iter().filter(|l| l.enabled) {
                        match download_filter_list(list) {
                            Ok(cnt) => {
                                ok_count += 1;
                                updates.push((list.id.clone(), cnt));
                            }
                            Err(e) => {
                                err_count += 1;
                                eprintln!("Filter list update warning: {e}");
                            }
                        }
                    }
                    if let Ok(mut w) = st.shared_state.write() {
                        for (lid, cnt) in updates {
                            if let Some(item) = w.config.filter_lists.iter_mut().find(|l| l.id == lid) {
                                item.rule_count = cnt;
                                item.last_updated = Some("updated".to_string());
                            }
                        }
                        let _ = w.config.save();
                        let total = rebuild_and_persist_engine(&mut w);
                        set_text(
                            st.status_label,
                            &format!("Updated {ok_count} list(s), {err_count} failed (kept cache) — {total} rules"),
                        );
                    }
                    st.changed.set(true);
                    st.refresh_list_box();
                }
                ID_LISTS_IMPORT => {
                    if let Some(path) = pick_txt_file(hwnd) {
                        if let Ok(raw) = std::fs::read_to_string(&path) {
                            let rules = parse_txt_import_rules(&raw);
                            let mut existing = read_text(st.custom_edit);
                            if !existing.is_empty() && !existing.ends_with('\n') {
                                existing.push_str("\r\n");
                            }
                            for rule in &rules {
                                existing.push_str(rule);
                                existing.push_str("\r\n");
                            }
                            set_text(st.custom_edit, &existing);
                        }
                    }
                }
                ID_LISTS_APPLY => {
                    let raw = read_text(st.custom_edit);
                    let rules: Vec<String> = raw
                        .lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect();
                    if let Ok(mut w) = st.shared_state.write() {
                        w.config.custom_rules = rules;
                        let _ = w.config.save();
                        let _ = rebuild_and_persist_engine(&mut w);
                    }
                    st.changed.set(true);
                    st.refresh_list_box();
                }
                ID_LISTS_NORMAL_BRAVE | ID_LISTS_NORMAL_DDG | ID_LISTS_PRIV_BRAVE | ID_LISTS_PRIV_DDG => {
                    let (cur_normal, cur_private) = {
                        let g = st.shared_state.read().unwrap();
                        (g.config.search_engine, g.config.private_search_engine)
                    };
                    let normal = match id {
                        ID_LISTS_NORMAL_BRAVE => SearchEngine::BraveSearch,
                        ID_LISTS_NORMAL_DDG => SearchEngine::DuckDuckGo,
                        _ => cur_normal,
                    };
                    let private = match id {
                        ID_LISTS_PRIV_BRAVE => SearchEngine::BraveSearch,
                        ID_LISTS_PRIV_DDG => SearchEngine::DuckDuckGo,
                        _ => cur_private,
                    };
                    let _ = save_search_engine(st.parent, &st.shared_state, normal, private);
                }
                ID_LISTS_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Rc::from_raw(ptr as *const ListsDlgState));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_txt_import_rules_skips_comments_and_blanks() {
        let raw = "! This is a comment\n\
                   ||example.com^$important\n\
                   \n\
                     ||tracker.com^   \n\
                   ! Another comment\n\
                   ||ads.com^";
        let rules = parse_txt_import_rules(raw);
        assert_eq!(
            rules,
            vec![
                "||example.com^$important".to_string(),
                "||tracker.com^".to_string(),
                "||ads.com^".to_string(),
            ]
        );
    }

    #[test]
    fn test_parse_txt_import_rules_empty_input() {
        let raw = "! only comments\n\n\n";
        let rules = parse_txt_import_rules(raw);
        assert!(rules.is_empty());
    }
}
