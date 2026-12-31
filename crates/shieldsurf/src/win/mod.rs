use crate::ipc::SharedShieldState;
use std::sync::{Arc, RwLock};

/// Windows browser entry point (implemented by `webview-engineer` in Phase 1).
pub fn launch_browser(
    _initial_url: Option<String>,
    _shared_state: Arc<RwLock<SharedShieldState>>,
    _smoke_test_secs: Option<u64>,
) {
    unimplemented!("Phase 1 Windows backend is implemented in the webview-engineer branch")
}
