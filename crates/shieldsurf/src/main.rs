mod adblock_engine;
mod app_core;
mod config;
mod default_lists;
mod extensions;
mod home;
mod ipc;
mod memory;
mod passwords;
mod privacy;
#[cfg(unix)]
mod tab;
mod ubo_resources;
#[cfg(unix)]
mod ui;
#[cfg(windows)]
mod win;

use crate::adblock_engine::ShieldEngine;
use crate::config::BrowserConfig;
use crate::ipc::SharedShieldState;
#[cfg(unix)]
use crate::ipc::{default_socket_path, start_ipc_server};
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

#[cfg(unix)]
fn locate_web_extension_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("libadblock_webext.so").exists() {
                return Some(dir.to_path_buf());
            }
            // Also check parent dir (e.g. target/debug/deps -> target/debug)
            if let Some(parent) = dir.parent() {
                if parent.join("libadblock_webext.so").exists() {
                    return Some(parent.to_path_buf());
                }
            }
        }
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "ShieldSurf — Ultra-low-memory Rust browser with Brave-powered adblocking\n\n\
             Usage:\n  shieldsurf [URL]\n\n\
             Shortcuts:\n  Ctrl+T         New Tab\n  Ctrl+Shift+N   New Private Window / Tab\n  \
             Ctrl+Tab       Next Tab\n  Ctrl+Shift+Tab Previous Tab\n  \
             Ctrl+W         Close Tab\n  Ctrl+L         Focus URL Bar\n  \
             Ctrl+R / F5    Reload\n  Ctrl+F         Find in Page\n  \
             Ctrl++ / Ctrl+- / Ctrl+0  Zoom\n  F12            DevTools"
        );
        return;
    }

    let mut initial_url: Option<String> = None;
    let mut smoke_test_secs: Option<u64> = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--smoke-test" {
            smoke_test_secs = Some(3);
        } else if !args[i].starts_with('-') && initial_url.is_none() {
            initial_url = Some(args[i].clone());
        }
        i += 1;
    }

    let config = BrowserConfig::load();
    let engine = ShieldEngine::load_or_build(&config);

    let shared_state = Arc::new(RwLock::new(SharedShieldState::new(config, engine)));

    #[cfg(unix)]
    {
        let socket_path = default_socket_path();

        if let Err(e) = start_ipc_server(socket_path.clone(), Arc::clone(&shared_state)) {
            eprintln!("Warning: Failed to start adblock IPC socket: {e}");
        }

        let ext_dir = locate_web_extension_dir();
        if ext_dir.is_none() {
            eprintln!(
                "Note: libadblock_webext.so not found next to binary; network request blocking disabled until built together in workspace."
            );
        }

        ui::launch_browser(
            initial_url,
            ext_dir.as_deref(),
            &socket_path,
            Arc::clone(&shared_state),
            smoke_test_secs,
        );

        let _ = std::fs::remove_file(&socket_path);
    }

    #[cfg(windows)]
    {
        win::launch_browser(initial_url, Arc::clone(&shared_state), smoke_test_secs);
    }
}
