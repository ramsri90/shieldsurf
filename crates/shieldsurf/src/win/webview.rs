use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{mpsc, Arc, RwLock};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Environment, ICoreWebView2Environment10,
    COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, CreateCoreWebView2ControllerCompletedHandler,
    DocumentTitleChangedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, SourceChangedEventHandler,
};
use windows::core::{BOOL, Error as WinError, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_POINTER, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_F5, VK_L, VK_N, VK_R, VK_SHIFT, VK_T, VK_TAB, VK_W,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::app_core::TabMeta;
use crate::ipc::SharedShieldState;
use crate::win::runtime::{wait_with_pump_w, wide_null, PumpError};

pub const WM_APP_SYNC_CHROME: u32 = WM_APP + 1;
pub const WM_APP_NEW_WINDOW: u32 = WM_APP + 2;
pub const WM_APP_SHORTCUT: u32 = WM_APP + 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum ShortcutAction {
    NewTab = 1,
    NewPrivateTab = 2,
    CloseTab = 3,
    FocusOmnibox = 4,
    Reload = 5,
    NextTab = 6,
    PrevTab = 7,
}

impl ShortcutAction {
    pub fn from_wparam(w: usize) -> Option<Self> {
        match w {
            1 => Some(Self::NewTab),
            2 => Some(Self::NewPrivateTab),
            3 => Some(Self::CloseTab),
            4 => Some(Self::FocusOmnibox),
            5 => Some(Self::Reload),
            6 => Some(Self::NextTab),
            7 => Some(Self::PrevTab),
            _ => None,
        }
    }

    /// Maps a virtual key + modifier state to a ShieldSurf shortcut.
    /// Private window shortcut is strictly `Ctrl+Shift+N`.
    pub fn match_key(vk: u16, ctrl: bool, shift: bool) -> Option<Self> {
        if ctrl && !shift && vk == VK_T.0 {
            Some(Self::NewTab)
        } else if ctrl && shift && vk == VK_N.0 {
            Some(Self::NewPrivateTab)
        } else if ctrl && !shift && vk == VK_W.0 {
            Some(Self::CloseTab)
        } else if ctrl && !shift && vk == VK_L.0 {
            Some(Self::FocusOmnibox)
        } else if (ctrl && !shift && vk == VK_R.0) || (!ctrl && !shift && vk == VK_F5.0) {
            Some(Self::Reload)
        } else if ctrl && !shift && vk == VK_TAB.0 {
            Some(Self::NextTab)
        } else if ctrl && shift && vk == VK_TAB.0 {
            Some(Self::PrevTab)
        } else {
            None
        }
    }
}

pub fn is_key_down(vk: i32) -> bool {
    (unsafe { GetKeyState(vk) } as u16 & 0x8000) != 0
}

#[derive(Default)]
struct EventTokens {
    navigation_starting: i64,
    navigation_completed: i64,
    document_title_changed: i64,
    source_changed: i64,
    new_window_requested: i64,
    accelerator_key_pressed: i64,
}

struct TabCloseGuard {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    tokens: RefCell<EventTokens>,
    closed: Cell<bool>,
}

impl TabCloseGuard {
    fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        let tokens = std::mem::take(&mut *self.tokens.borrow_mut());
        unsafe {
            if tokens.navigation_starting != 0 {
                let _ = self.webview.remove_NavigationStarting(tokens.navigation_starting);
            }
            if tokens.navigation_completed != 0 {
                let _ = self.webview.remove_NavigationCompleted(tokens.navigation_completed);
            }
            if tokens.document_title_changed != 0 {
                let _ = self.webview.remove_DocumentTitleChanged(tokens.document_title_changed);
            }
            if tokens.source_changed != 0 {
                let _ = self.webview.remove_SourceChanged(tokens.source_changed);
            }
            if tokens.new_window_requested != 0 {
                let _ = self.webview.remove_NewWindowRequested(tokens.new_window_requested);
            }
            if tokens.accelerator_key_pressed != 0 {
                let _ = self
                    .controller
                    .remove_AcceleratorKeyPressed(tokens.accelerator_key_pressed);
            }
            let _ = self.controller.SetIsVisible(false);
            let _ = self.controller.Close();
        }
    }
}

impl Drop for TabCloseGuard {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Clone)]
pub struct TabWebView {
    #[allow(dead_code)]
    pub id: u64,
    pub is_private: bool,
    pub meta: Rc<RefCell<TabMeta>>,
    pub browser_process_id: Option<u32>,
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    close_guard: Rc<TabCloseGuard>,
    /// Tracks the virtual `shield://` URL currently rendered via `NavigateToString`
    /// so WebView2's internal `about:blank` source/title events don't clobber the omnibox.
    showing_shield_url: Rc<RefCell<Option<String>>>,
    /// Set when navigating back/forward via our history stack so we don't truncate forward entries.
    suppress_history_push: Rc<Cell<bool>>,
}

impl TabWebView {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        id: u64,
        parent_hwnd: HWND,
        env: &ICoreWebView2Environment,
        initial_url: &str,
        is_private: bool,
        bounds: RECT,
        pending_new_windows: Rc<RefCell<VecDeque<(String, bool)>>>,
        shared_state: &Arc<RwLock<SharedShieldState>>,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<windows::core::Result<ICoreWebView2Controller>>();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |error_code, controller| {
                let payload = match error_code {
                    Ok(()) => controller.ok_or_else(|| WinError::from_hresult(E_POINTER)),
                    Err(e) => Err(e),
                };
                let _ = tx.send(payload);
                Ok(())
            },
        ));

        let create_res = if is_private {
            let env10 = env.cast::<ICoreWebView2Environment10>().map_err(|err| {
                format!(
                    "Private tabs require ICoreWebView2Environment10 support in WebView2 Runtime: {} (0x{:08X})",
                    err.message(),
                    err.code().0 as u32
                )
            })?;
            let options = unsafe { env10.CreateCoreWebView2ControllerOptions() }.map_err(|err| {
                format!(
                    "Failed to create private tab controller options: {} (0x{:08X})",
                    err.message(),
                    err.code().0 as u32
                )
            })?;
            unsafe { options.SetIsInPrivateModeEnabled(true) }.map_err(|err| {
                format!(
                    "Failed to enable InPrivate mode for private tab: {} (0x{:08X})",
                    err.message(),
                    err.code().0 as u32
                )
            })?;
            unsafe { env10.CreateCoreWebView2ControllerWithOptions(parent_hwnd, &options, &handler) }
        } else {
            unsafe { env.CreateCoreWebView2Controller(parent_hwnd, &handler) }
        };

        if let Err(err) = create_res {
            return Err(format!(
                "Failed to start WebView2 controller creation: {} (0x{:08X})",
                err.message(),
                err.code().0 as u32
            ));
        }

        let controller = match wait_with_pump_w(rx) {
            Ok(Ok(ctrl)) => ctrl,
            Ok(Err(err)) => {
                return Err(format!(
                    "WebView2 controller creation failed: {} (0x{:08X})",
                    err.message(),
                    err.code().0 as u32
                ));
            }
            Err(PumpError::Windows(err)) => {
                return Err(format!(
                    "Message pump failed while creating WebView2 controller: {} (0x{:08X})",
                    err.message(),
                    err.code().0 as u32
                ));
            }
            Err(PumpError::Canceled) => {
                return Err("Window closed while creating WebView2 tab.".to_string());
            }
            Err(PumpError::Disconnected) => {
                return Err("WebView2 controller callback channel closed unexpectedly.".to_string());
            }
        };

        let webview = unsafe { controller.CoreWebView2() }.map_err(|err| {
            format!(
                "Failed to obtain ICoreWebView2 interface: {} (0x{:08X})",
                err.message(),
                err.code().0 as u32
            )
        })?;

        unsafe {
            let _ = controller.SetBounds(bounds);
            let _ = controller.SetIsVisible(true);
            if let Ok(settings) = webview.Settings() {
                let _ = settings.SetIsScriptEnabled(true);
                let _ = settings.SetAreDefaultScriptDialogsEnabled(true);
                let _ = settings.SetIsStatusBarEnabled(true);
                let _ = settings.SetAreDevToolsEnabled(true);
                let _ = settings.SetAreDefaultContextMenusEnabled(true);
                let _ = settings.SetIsBuiltInErrorPageEnabled(true);
            }
        }

        let mut pid: u32 = 0;
        let browser_process_id = unsafe { webview.BrowserProcessId(&mut pid) }
            .ok()
            .filter(|_| pid != 0)
            .map(|_| pid);

        let meta = Rc::new(RefCell::new(TabMeta::new(id, id, initial_url, is_private)));
        let showing_shield_url = Rc::new(RefCell::new(None::<String>));
        let suppress_history_push = Rc::new(Cell::new(false));
        let mut tokens = EventTokens::default();

        // Phase 1: intentionally DO NOT register WebMessageReceived (untrusted web content).
        register_event_handlers(
            parent_hwnd,
            id,
            is_private,
            &controller,
            &webview,
            &meta,
            &showing_shield_url,
            &suppress_history_push,
            &pending_new_windows,
            &mut tokens,
        );

        let close_guard = Rc::new(TabCloseGuard {
            controller: controller.clone(),
            webview: webview.clone(),
            tokens: RefCell::new(tokens),
            closed: Cell::new(false),
        });

        let tab = Self {
            id,
            is_private,
            meta,
            browser_process_id,
            controller,
            webview,
            close_guard,
            showing_shield_url,
            suppress_history_push,
        };

        tab.navigate(initial_url, shared_state);
        Ok(tab)
    }

    pub fn navigate(&self, raw_url: &str, shared_state: &Arc<RwLock<SharedShieldState>>) {
        let trimmed = raw_url.trim();
        let target = if trimmed.is_empty() {
            "shield://home"
        } else {
            trimmed
        };

        if target.starts_with("shield://") {
            self.load_shield_page(target, shared_state, true);
            return;
        }

        *self.showing_shield_url.borrow_mut() = None;
        self.suppress_history_push.set(false);
        {
            let mut m = self.meta.borrow_mut();
            m.record_navigation(target);
            m.is_loading = true;
        }
        let target_w = wide_null(target);
        unsafe {
            let _ = self.webview.Navigate(PCWSTR::from_raw(target_w.as_ptr()));
        }
    }

    fn load_shield_page(
        &self,
        shield_url: &str,
        shared_state: &Arc<RwLock<SharedShieldState>>,
        record_history: bool,
    ) {
        *self.showing_shield_url.borrow_mut() = Some(shield_url.to_string());
        {
            let mut m = self.meta.borrow_mut();
            if record_history {
                m.record_navigation(shield_url);
            } else {
                m.url = shield_url.to_string();
            }
            m.title = default_shield_title(self.is_private);
            m.is_loading = true;
        }
        let html = crate::home::render_home_html(shared_state, self.is_private);
        let html_w = wide_null(&html);
        unsafe {
            let _ = self
                .webview
                .NavigateToString(PCWSTR::from_raw(html_w.as_ptr()));
        }
    }

    pub fn go_back(&self, shared_state: &Arc<RwLock<SharedShieldState>>) {
        let target = {
            let mut m = self.meta.borrow_mut();
            if !m.can_go_back() {
                None
            } else {
                m.history_index -= 1;
                Some(m.history_stack[m.history_index].clone())
            }
        };

        if let Some(url) = target {
            self.navigate_history_target(&url, false, shared_state);
            return;
        }

        let mut can_back = BOOL(0);
        if unsafe { self.webview.CanGoBack(&mut can_back) }.is_ok() && can_back.as_bool() {
            self.suppress_history_push.set(true);
            unsafe {
                let _ = self.webview.GoBack();
            }
        }
    }

    pub fn go_forward(&self, shared_state: &Arc<RwLock<SharedShieldState>>) {
        let target = {
            let mut m = self.meta.borrow_mut();
            if !m.can_go_forward() {
                None
            } else {
                m.history_index += 1;
                Some(m.history_stack[m.history_index].clone())
            }
        };

        if let Some(url) = target {
            self.navigate_history_target(&url, true, shared_state);
            return;
        }

        let mut can_fwd = BOOL(0);
        if unsafe { self.webview.CanGoForward(&mut can_fwd) }.is_ok() && can_fwd.as_bool() {
            self.suppress_history_push.set(true);
            unsafe {
                let _ = self.webview.GoForward();
            }
        }
    }

    fn navigate_history_target(
        &self,
        url: &str,
        forward: bool,
        shared_state: &Arc<RwLock<SharedShieldState>>,
    ) {
        if url.starts_with("shield://") {
            self.load_shield_page(url, shared_state, false);
            return;
        }

        *self.showing_shield_url.borrow_mut() = None;
        self.suppress_history_push.set(true);
        {
            let mut m = self.meta.borrow_mut();
            m.url = url.to_string();
            m.is_loading = true;
        }

        let can_native = if forward {
            let mut ok = BOOL(0);
            unsafe { self.webview.CanGoForward(&mut ok) }.is_ok() && ok.as_bool()
        } else {
            let mut ok = BOOL(0);
            unsafe { self.webview.CanGoBack(&mut ok) }.is_ok() && ok.as_bool()
        };

        if can_native {
            unsafe {
                if forward {
                    let _ = self.webview.GoForward();
                } else {
                    let _ = self.webview.GoBack();
                }
            }
        } else {
            let url_w = wide_null(url);
            unsafe {
                let _ = self.webview.Navigate(PCWSTR::from_raw(url_w.as_ptr()));
            }
        }
    }

    pub fn reload(&self, shared_state: &Arc<RwLock<SharedShieldState>>) {
        let shield_url = self.showing_shield_url.borrow().clone();
        if let Some(url) = shield_url {
            self.load_shield_page(&url, shared_state, false);
            return;
        }
        self.meta.borrow_mut().is_loading = true;
        unsafe {
            let _ = self.webview.Reload();
        }
    }

    pub fn set_bounds(&self, rect: RECT) {
        unsafe {
            let _ = self.controller.SetBounds(rect);
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let _ = self.controller.SetIsVisible(visible);
        }
    }

    pub fn notify_parent_window_position_changed(&self) {
        unsafe {
            let _ = self.controller.NotifyParentWindowPositionChanged();
        }
    }

    pub fn focus(&self) {
        unsafe {
            let _ = self
                .controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }

    pub fn url(&self) -> String {
        self.meta.borrow().url.clone()
    }

    pub fn title(&self) -> String {
        self.meta.borrow().title.clone()
    }

    pub fn is_loading(&self) -> bool {
        self.meta.borrow().is_loading
    }

    pub fn can_go_back(&self) -> bool {
        if self.meta.borrow().can_go_back() {
            return true;
        }
        let mut ok = BOOL(0);
        unsafe { self.webview.CanGoBack(&mut ok) }.is_ok() && ok.as_bool()
    }

    pub fn can_go_forward(&self) -> bool {
        if self.meta.borrow().can_go_forward() {
            return true;
        }
        let mut ok = BOOL(0);
        unsafe { self.webview.CanGoForward(&mut ok) }.is_ok() && ok.as_bool()
    }

    pub fn close(&mut self) {
        self.close_guard.close();
    }
}

fn default_shield_title(is_private: bool) -> String {
    if is_private {
        "Private Tab".to_string()
    } else {
        "New Tab".to_string()
    }
}

fn is_internal_blank_uri(uri: &str) -> bool {
    uri.is_empty()
        || uri == "about:blank"
        || uri.starts_with("data:text/html")
}

#[allow(clippy::too_many_arguments)]
fn register_event_handlers(
    parent_hwnd: HWND,
    tab_id: u64,
    is_private: bool,
    controller: &ICoreWebView2Controller,
    webview: &ICoreWebView2,
    meta: &Rc<RefCell<TabMeta>>,
    showing_shield_url: &Rc<RefCell<Option<String>>>,
    suppress_history_push: &Rc<Cell<bool>>,
    pending_new_windows: &Rc<RefCell<VecDeque<(String, bool)>>>,
    tokens: &mut EventTokens,
) {
    // NavigationStarting
    {
        let meta = Rc::clone(meta);
        let shield = Rc::clone(showing_shield_url);
        let suppress = Rc::clone(suppress_history_push);
        let handler = NavigationStartingEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut uri_pwstr = PWSTR::null();
            let uri = if unsafe { args.Uri(&mut uri_pwstr) }.is_ok() && !uri_pwstr.is_null() {
                take_pwstr(uri_pwstr)
            } else {
                String::new()
            };

            let keeping_shield = shield.borrow().is_some() && is_internal_blank_uri(&uri);
            {
                let mut m = meta.borrow_mut();
                m.is_loading = true;
                if !keeping_shield && !uri.is_empty() && !is_internal_blank_uri(&uri) {
                    *shield.borrow_mut() = None;
                    if suppress.get() {
                        m.url = uri;
                    } else {
                        m.record_navigation(&uri);
                    }
                }
            }
            let _ = unsafe { PostMessageW(Some(parent_hwnd), WM_APP_SYNC_CHROME, WPARAM(tab_id as usize), LPARAM(0)) };
            Ok(())
        }));
        let mut token = 0i64;
        if unsafe { webview.add_NavigationStarting(&handler, &mut token) }.is_ok() {
            tokens.navigation_starting = token;
        }
    }

    // NavigationCompleted
    {
        let meta = Rc::clone(meta);
        let shield = Rc::clone(showing_shield_url);
        let suppress = Rc::clone(suppress_history_push);
        let handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
            let mut success = BOOL(0);
            if let Some(args) = args {
                let _ = unsafe { args.IsSuccess(&mut success) };
            }
            suppress.set(false);
            let live_uri = sender.and_then(|wv| {
                let mut pw = PWSTR::null();
                if unsafe { wv.Source(&mut pw) }.is_ok() && !pw.is_null() {
                    Some(take_pwstr(pw))
                } else {
                    None
                }
            });
            {
                let mut m = meta.borrow_mut();
                m.is_loading = false;
                if let Some(uri) = live_uri {
                    let keeping_shield = shield.borrow().is_some() && is_internal_blank_uri(&uri);
                    if !keeping_shield && !is_internal_blank_uri(&uri) {
                        *shield.borrow_mut() = None;
                        m.url = uri;
                    }
                }
                if !success.as_bool() && m.title.is_empty() {
                    m.title = m.url.clone();
                }
            }
            let _ = unsafe { PostMessageW(Some(parent_hwnd), WM_APP_SYNC_CHROME, WPARAM(tab_id as usize), LPARAM(0)) };
            Ok(())
        }));
        let mut token = 0i64;
        if unsafe { webview.add_NavigationCompleted(&handler, &mut token) }.is_ok() {
            tokens.navigation_completed = token;
        }
    }

    // SourceChanged
    {
        let meta = Rc::clone(meta);
        let shield = Rc::clone(showing_shield_url);
        let suppress = Rc::clone(suppress_history_push);
        let handler = SourceChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv) = sender else {
                return Ok(());
            };
            let mut pw = PWSTR::null();
            if unsafe { wv.Source(&mut pw) }.is_ok() && !pw.is_null() {
                let uri = take_pwstr(pw);
                let keeping_shield = shield.borrow().is_some() && is_internal_blank_uri(&uri);
                if !keeping_shield && !is_internal_blank_uri(&uri) {
                    *shield.borrow_mut() = None;
                    let mut m = meta.borrow_mut();
                    if suppress.get() {
                        m.url = uri;
                    } else {
                        m.record_navigation(&uri);
                    }
                    let _ = unsafe {
                        PostMessageW(
                            Some(parent_hwnd),
                            WM_APP_SYNC_CHROME,
                            WPARAM(tab_id as usize),
                            LPARAM(0),
                        )
                    };
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        if unsafe { webview.add_SourceChanged(&handler, &mut token) }.is_ok() {
            tokens.source_changed = token;
        }
    }

    // DocumentTitleChanged
    {
        let meta = Rc::clone(meta);
        let shield = Rc::clone(showing_shield_url);
        let handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv) = sender else {
                return Ok(());
            };
            if shield.borrow().is_some() {
                meta.borrow_mut().title = default_shield_title(is_private);
            } else {
                let mut pw = PWSTR::null();
                if unsafe { wv.DocumentTitle(&mut pw) }.is_ok() && !pw.is_null() {
                    let title = take_pwstr(pw);
                    let mut m = meta.borrow_mut();
                    if !title.trim().is_empty() && !is_internal_blank_uri(&title) {
                        m.title = title;
                    } else if !m.url.is_empty() {
                        m.title = m.url.clone();
                    }
                }
            }
            let _ = unsafe { PostMessageW(Some(parent_hwnd), WM_APP_SYNC_CHROME, WPARAM(tab_id as usize), LPARAM(0)) };
            Ok(())
        }));
        let mut token = 0i64;
        if unsafe { webview.add_DocumentTitleChanged(&handler, &mut token) }.is_ok() {
            tokens.document_title_changed = token;
        }
    }

    // NewWindowRequested -> open in new tab (preserving is_private)
    {
        let queue = Rc::clone(pending_new_windows);
        let handler = NewWindowRequestedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut pw = PWSTR::null();
            let uri = if unsafe { args.Uri(&mut pw) }.is_ok() && !pw.is_null() {
                take_pwstr(pw)
            } else {
                String::new()
            };
            let _ = unsafe { args.SetHandled(true) };
            if !uri.is_empty() && uri != "about:blank" {
                queue.borrow_mut().push_back((uri, is_private));
                let _ = unsafe { PostMessageW(Some(parent_hwnd), WM_APP_NEW_WINDOW, WPARAM(0), LPARAM(0)) };
            }
            Ok(())
        }));
        let mut token = 0i64;
        if unsafe { webview.add_NewWindowRequested(&handler, &mut token) }.is_ok() {
            tokens.new_window_requested = token;
        }
    }

    // AcceleratorKeyPressed -> intercept shortcuts before WebView2 built-ins (incl. Ctrl+Shift+N)
    {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND(0);
            if unsafe { args.KeyEventKind(&mut kind) }.is_err() {
                return Ok(());
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }
            let mut vk = 0u32;
            if unsafe { args.VirtualKey(&mut vk) }.is_err() {
                return Ok(());
            }
            let ctrl = is_key_down(VK_CONTROL.0 as i32);
            let shift = is_key_down(VK_SHIFT.0 as i32);
            if let Some(action) = ShortcutAction::match_key(vk as u16, ctrl, shift) {
                let _ = unsafe { args.SetHandled(true) };
                let _ = unsafe {
                    PostMessageW(
                        Some(parent_hwnd),
                        WM_APP_SHORTCUT,
                        WPARAM(action as usize),
                        LPARAM(0),
                    )
                };
            }
            Ok(())
        }));
        let mut token = 0i64;
        if unsafe { controller.add_AcceleratorKeyPressed(&handler, &mut token) }.is_ok() {
            tokens.accelerator_key_pressed = token;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shortcut_match_key_includes_ctrl_tab_and_private_window() {
        assert_eq!(ShortcutAction::match_key(VK_T.0, true, false), Some(ShortcutAction::NewTab));
        assert_eq!(
            ShortcutAction::match_key(VK_N.0, true, true),
            Some(ShortcutAction::NewPrivateTab)
        );
        assert_eq!(ShortcutAction::match_key(VK_TAB.0, true, false), Some(ShortcutAction::NextTab));
        assert_eq!(ShortcutAction::match_key(VK_TAB.0, true, true), Some(ShortcutAction::PrevTab));
        assert_eq!(ShortcutAction::match_key(VK_TAB.0, false, false), None);
    }
}
