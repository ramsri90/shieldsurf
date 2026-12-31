use std::path::{Path, PathBuf};
use std::sync::mpsc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, GetAvailableCoreWebView2BrowserVersionString,
    ICoreWebView2Environment, ICoreWebView2EnvironmentOptions,
};
use webview2_com::{take_pwstr, CreateCoreWebView2EnvironmentCompletedHandler};
use windows::core::{Error as WinError, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    E_ACCESSDENIED, E_POINTER, ERROR_FILE_NOT_FOUND, ERROR_LOCK_VIOLATION,
    ERROR_SHARING_VIOLATION, HWND,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MessageBoxW, PostQuitMessage, TranslateMessage,
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MSG,
};

pub const WEBVIEW2_BOOTSTRAPPER_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

#[derive(Debug)]
pub enum PumpError {
    Windows(WinError),
    Canceled,
    Disconnected,
}

/// Encodes a Rust `&str` as a null-terminated UTF-16 buffer for Win32/COM calls.
pub fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Displays a simple Win32 message box with UTF-16 text.
pub fn show_message_box(parent: Option<HWND>, title: &str, body: &str, is_error: bool) {
    let title_w = wide_null(title);
    let body_w = wide_null(body);
    let flags = MB_OK | if is_error { MB_ICONERROR } else { MB_ICONINFORMATION };
    unsafe {
        let _ = MessageBoxW(
            parent,
            PCWSTR::from_raw(body_w.as_ptr()),
            PCWSTR::from_raw(title_w.as_ptr()),
            flags,
        );
    }
}

/// Returns the installed Evergreen WebView2 Runtime version string, if available.
pub fn check_webview2_runtime() -> Option<String> {
    let mut version_pwstr = PWSTR::null();
    let result = unsafe {
        GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version_pwstr)
    };
    if result.is_err() || version_pwstr.is_null() {
        return None;
    }
    let version = take_pwstr(version_pwstr);
    let trimmed = version.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Shows a friendly non-admin dialog telling the user how to install WebView2 Runtime.
pub fn show_missing_runtime_dialog(parent: Option<HWND>) {
    let body = format!(
        "ShieldSurf requires the Microsoft Edge WebView2 Runtime to display web pages.\n\n\
         It does not appear to be installed on this computer.\n\n\
         Please download and install the Evergreen Bootstrapper (no admin rights required):\n\
         {WEBVIEW2_BOOTSTRAPPER_URL}\n\n\
         After installation finishes, restart ShieldSurf."
    );
    show_message_box(parent, "WebView2 Runtime Required — ShieldSurf", &body, true);
}

/// Returns the shared WebView2 user data folder under `BrowserConfig::data_dir()`.
pub fn user_data_dir() -> PathBuf {
    crate::config::BrowserConfig::data_dir().join("webview")
}

/// Ensures the WebView2 user data directory exists and is writable.
pub fn ensure_user_data_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|err| {
        let kind = err.kind();
        let hint = if kind == std::io::ErrorKind::PermissionDenied {
            "Permission denied. Check folder permissions or run from a writable user account."
        } else {
            "Make sure the disk has free space and the path is not blocked by another program."
        };
        format!(
            "Failed to create ShieldSurf browser profile folder:\n{}\n\nError: {err}\n{hint}",
            dir.display()
        )
    })
}

/// Pumps Unicode Win32 messages on the UI thread until `rx` receives an async COM result.
pub fn wait_with_pump_w<T>(rx: mpsc::Receiver<T>) -> Result<T, PumpError> {
    let mut msg = MSG::default();
    loop {
        match rx.try_recv() {
            Ok(value) => return Ok(value),
            Err(mpsc::TryRecvError::Disconnected) => return Err(PumpError::Disconnected),
            Err(mpsc::TryRecvError::Empty) => {}
        }

        let res = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        match res.0 {
            -1 => return Err(PumpError::Windows(WinError::from_win32())),
            0 => {
                // Re-post WM_QUIT so the outer message loop exits cleanly too.
                unsafe { PostQuitMessage(msg.wParam.0 as i32) };
                return Err(PumpError::Canceled);
            }
            _ => unsafe {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            },
        }
    }
}

const fn hresult_from_win32(code: u32) -> i32 {
    if code == 0 {
        0
    } else {
        ((code & 0x0000_FFFF) | (7 << 16) | 0x8000_0000) as i32
    }
}

/// Formats a WebView2 environment creation error into an actionable message.
pub fn format_init_error(err: &WinError, data_dir: &Path) -> String {
    let code = err.code();
    let sharing_hr = HRESULT(hresult_from_win32(ERROR_SHARING_VIOLATION.0));
    let lock_hr = HRESULT(hresult_from_win32(ERROR_LOCK_VIOLATION.0));
    let not_found_hr = HRESULT(hresult_from_win32(ERROR_FILE_NOT_FOUND.0));

    if code == sharing_hr || code == lock_hr {
        format!(
            "ShieldSurf could not open its WebView2 profile folder because it is locked or in use:\n{}\n\n\
             Close any other ShieldSurf windows or background processes and try again.\n\n\
             Details: {} (0x{:08X})",
            data_dir.display(),
            err.message(),
            code.0 as u32
        )
    } else if code == E_ACCESSDENIED {
        format!(
            "ShieldSurf does not have permission to access its WebView2 profile folder:\n{}\n\n\
             Details: {} (0x{:08X})",
            data_dir.display(),
            err.message(),
            code.0 as u32
        )
    } else if code == not_found_hr {
        format!(
            "WebView2 Runtime files could not be found.\n\n\
             Please reinstall the Evergreen Bootstrapper from:\n{WEBVIEW2_BOOTSTRAPPER_URL}\n\n\
             Details: {} (0x{:08X})",
            err.message(),
            code.0 as u32
        )
    } else {
        format!(
            "Failed to initialize the WebView2 Runtime.\n\n\
             Profile folder: {}\n\
             Details: {} (0x{:08X})",
            data_dir.display(),
            err.message(),
            code.0 as u32
        )
    }
}

/// Creates ONE shared `ICoreWebView2Environment` to be reused across all tabs.
pub fn create_shared_environment(data_dir: &Path) -> Result<ICoreWebView2Environment, String> {
    ensure_user_data_dir(data_dir)?;

    let data_dir_str = data_dir.to_string_lossy();
    let data_dir_w = wide_null(&data_dir_str);

    let (tx, rx) = mpsc::channel::<windows::core::Result<ICoreWebView2Environment>>();
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |error_code, environment| {
            let payload = match error_code {
                Ok(()) => environment.ok_or_else(|| WinError::from_hresult(E_POINTER)),
                Err(e) => Err(e),
            };
            let _ = tx.send(payload);
            Ok(())
        },
    ));

    let init_res = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            PCWSTR::from_raw(data_dir_w.as_ptr()),
            None::<&ICoreWebView2EnvironmentOptions>,
            &handler,
        )
    };
    if let Err(err) = init_res {
        return Err(format_init_error(&err, data_dir));
    }

    match wait_with_pump_w(rx) {
        Ok(Ok(env)) => Ok(env),
        Ok(Err(err)) => Err(format_init_error(&err, data_dir)),
        Err(PumpError::Windows(err)) => Err(format_init_error(&err, data_dir)),
        Err(PumpError::Canceled) => Err("Startup was canceled before WebView2 finished initializing.".to_string()),
        Err(PumpError::Disconnected) => {
            Err("WebView2 environment initialization ended unexpectedly without responding.".to_string())
        }
    }
}
