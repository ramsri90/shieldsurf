mod adblock_bridge;
mod dialogs;
mod runtime;
mod webview;
mod window;

use std::mem::size_of;
use std::sync::{Arc, RwLock};

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

use crate::ipc::SharedShieldState;

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_sta() -> Result<Self, windows::core::HRESULT> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninit: true,
            })
        } else {
            Err(hr)
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// Installs a panic hook that appends crash diagnostics to `%LOCALAPPDATA%\shieldsurf\crash.log`
/// without recording any tab or private-mode URLs.
fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };

        let entry = format!(
            "=== ShieldSurf Crash [unix={ts} thread={thread} loc={loc}] ===\n{msg}\n{bt}\n"
        );
        let dir = crate::config::BrowserConfig::data_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
            let log_path = dir.join("crash.log");
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)
            {
                use std::io::Write;
                let _ = f.write_all(entry.as_bytes());
            }
        }
        eprintln!("{entry}");
        prev(info);
    }));
}

/// Windows browser entry point (Phase 1: Win32 window + shared WebView2 environment + tabs).
pub fn launch_browser(
    initial_url: Option<String>,
    shared_state: Arc<RwLock<SharedShieldState>>,
    smoke_test_secs: Option<u64>,
) {
    install_panic_hook();
    // Enable Per-Monitor V2 DPI awareness before creating any windows.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let _com = match ComGuard::init_sta() {
        Ok(guard) => guard,
        Err(hr) => {
            let msg = format!(
                "Failed to initialize COM (STA) for WebView2 (HRESULT 0x{:08X}).",
                hr.0 as u32
            );
            eprintln!("{msg}");
            runtime::show_message_box(None, "ShieldSurf Startup Error", &msg, true);
            return;
        }
    };

    let icc = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_STANDARD_CLASSES,
    };
    unsafe {
        let _ = InitCommonControlsEx(&icc);
    }

    if runtime::check_webview2_runtime().is_none() {
        eprintln!(
            "WebView2 Runtime not found. Install from {}",
            runtime::WEBVIEW2_BOOTSTRAPPER_URL
        );
        runtime::show_missing_runtime_dialog(None);
        return;
    }

    let manager = window::WindowManager::new(Arc::clone(&shared_state));
    let data_dir = runtime::user_data_dir();
    let env = match runtime::create_shared_environment(&data_dir) {
        Ok(env) => env,
        Err(err) => {
            eprintln!("{err}");
            runtime::show_message_box(None, "WebView2 Initialization Error", &err, true);
            return;
        }
    };
    manager.set_environment(env);

    let start_url = match initial_url.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            let engine = shared_state
                .read()
                .map(|g| g.config.search_engine_for(false))
                .unwrap_or_default();
            crate::privacy::resolve_omnibox_input(raw, engine)
        }
        _ => "shield://home".to_string(),
    };

    let app = match manager.open_window(false, &start_url) {
        Ok(app) => app,
        Err(err) => {
            eprintln!("{err}");
            runtime::show_message_box(None, "Failed to Create Initial Window", &err, true);
            return;
        }
    };

    if let Some(secs) = smoke_test_secs {
        app.start_smoke_timer(secs);
    } else {
        // Background sync for enabled filter lists that have not been cached locally yet.
        let sync_state = Arc::clone(&shared_state);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let lists = sync_state
                .read()
                .map(|g| g.config.filter_lists.clone())
                .unwrap_or_default();
            let mut updates: Vec<(String, usize)> = Vec::new();
            for list in lists.iter().filter(|l| l.enabled) {
                if !crate::adblock_engine::list_file_path(&list.id).exists() {
                    if let Ok(cnt) = crate::adblock_engine::download_filter_list(list) {
                        updates.push((list.id.clone(), cnt));
                    }
                }
            }
            if !updates.is_empty() {
                if let Ok(mut w) = sync_state.write() {
                    for (lid, cnt) in updates {
                        if let Some(item) = w.config.filter_lists.iter_mut().find(|l| l.id == lid) {
                            item.rule_count = cnt;
                            item.last_updated = Some("synced".to_string());
                        }
                    }
                    let _ = w.config.save();
                    let _ = crate::app_core::rebuild_and_persist_engine(&mut w);
                }
            }
        });
    }

    manager.run_message_loop();
}
