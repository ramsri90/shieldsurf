# ShieldSurf Windows Port — Progress Log

- **Branch:** `windows-port` (baseline `91084a3` — "Add per-tab search engine selection and update private tab shortcut")
- **Phase status:** **Phase 1 (Foundation) — Hotfix applied, awaiting user approval before Phase 2.**
- **Subagent definitions:** `.agents/agents/{auditor,core-engineer,webview-engineer,qa-reviewer}.md`

## Phase Checklist
- [x] **Phase 0 — Audit:** Repo read-only audit, feature inventory, portability map, architecture recommendation, risk register.
- [x] **Phase 1 — Foundation:** Target-gated `Cargo.toml`s & `adblock_webext`; shared interfaces (`app_core.rs`, `ipc::evaluate_request`); Windows backends (`config.rs`, `adblock_engine.rs` via `ureq`, `memory.rs` `Private WS`, `passwords.rs` DPAPI, `extensions.rs` path traversal fix + tests, `ubo_resources.rs` JS bridge); Win32 + WebView2 foundation (`win/mod.rs`, `runtime.rs`, `webview.rs`, `window.rs`), panic hook (`%LOCALAPPDATA%\shieldsurf\crash.log`), multi-tab `--smoke-test`, `--release` build, 22/22 unit tests.
- [ ] **Phase 2 — Adblock:** `WebResourceRequested` + CDP `Fetch`, redirects, `+js()` scriptlets, cosmetic/procedural filtering, element picker, Medium Mode, Block Remote Fonts, filter lists sync/editor/import.
- [ ] **Phase 3 — Search & Private Mode:** Brave/DuckDuckGo toolbar popover + Filter Lists & Settings dropdowns, `shield://home` search parity, all shortcuts (`Ctrl+F`, `Ctrl++`/`-`/`0`, `F12`), `IsInPrivateModeEnabled` profile isolation.
- [ ] **Phase 4 — Remaining Features:** Sleeping tabs, memory governor & live `Private WS` RAM monitor, DPAPI Password Manager UI, Bookmarks & History UI, Extensions UI, Downloads (`%USERPROFILE%\Downloads`), Find, Zoom, DevTools.
- [ ] **Phase 5 — Release:** Full test suite, `.github/workflows` (`windows-latest` + Linux), packaging (`.ico`, manifest, version resource), README Windows instructions, final parity report.

## Phase 1 Correction & Root Cause Log
- **Earlier gap:** The initial Phase 1 `--smoke-test` (`8304c6d`) only launched 1 initial tab and exited; it did **not** exercise opening new tabs (`+`, `Ctrl+T`, `Ctrl+Shift+N`), duplicating tabs, switching tabs, or closing middle tabs.
- **Root cause found (`RUST_BACKTRACE=1`):** `AppWindow::open_tab` held `self.tabs.borrow_mut()` while calling `prev.set_visible(false)` (`ICoreWebView2Controller::SetIsVisible(false)`). Hiding the focused WebView2 child HWND caused Windows to synchronously dispatch `WM_SETFOCUS` to `main_wnd_proc`, which called `app.tabs.borrow()` -> `panic!("RefCell already mutably borrowed")` inside `extern "system" fn main_wnd_proc` -> non-unwinding panic abort.
- **Fix:** Made `TabWebView` `Clone` (via `Rc<TabCloseGuard>`) and `Controls` `Copy`; dropped all `RefCell` borrows (`tabs`, `controls`) before any WebView2 COM or Win32 call across `open_tab`, `duplicate_tab`, `switch_to_tab`, `close_tab`, `layout_chrome`, and `main_wnd_proc`. Added a panic hook writing to `%LOCALAPPDATA%\shieldsurf\crash.log` without tab URLs, and extended `--smoke-test` to open multiple normal/private/duplicated tabs, switch between them, and close middle tabs (exiting non-zero on failure).

## Known Baseline Bugs Found During Audit (Ask Before Changing Linux Behavior)
1. `memory.rs:157-159` hardcodes `CacheModel::WebBrowser` and `tab.rs:38` hardcodes `set_enable_page_cache(true)` (ignoring `low_memory_mode`).
2. `passwords.rs` on Linux stores plaintext JSON (`0o600` permissions only). (Windows uses DPAPI.)
3. `ui.rs:2853-2860` Password Manager Delete captures stale `idx` and doesn't rebuild the list.
4. `ui.rs:2351,2574` assign `w.engine = ...` directly instead of calling `set_engine(...)`, skipping `cosmetic_cache.clear()` and cache persistence.
5. `ui.rs:1859,2698,2841` pass unescaped strings to `set_markup(...)`.
6. `ui.rs:711-723` bookmarks bar never refreshes after `toggle_bookmark_active`.
7. `config.rs:88` `block_third_party_cookies` has no UI toggle in `ui.rs`.
8. `ui.rs:1934-1988` quick shield toggles save config without reloading or clearing cosmetic cache.
9. `ui.rs:1320-1356` password capture prompt fires in private tabs.
10. `extensions.rs` (`L173-183` in original): drops `css_bundle` if `js_bundle` is non-empty. (Path traversal bug in `extensions.rs` is **fixed** in shared code with unit tests.)
11. `ui.rs:1132` vs `2050`: `auto_sleep` skips `shield://` tabs while `Sleep All` sleeps them.
12. `adblock_engine.rs:165` `estimate_rule_count` drifts from `build_fresh` line counting.
13. `adblock_engine.rs:168-181` `compute_config_fingerprint` hashes byte length, not content hash.
14. `adblock_engine.rs:97` hardcodes `"get"` HTTP method.
15. `ipc.rs:180-192` uses suffix matching instead of eTLD+1 for third-party check.
16. `ui.rs:265-272` returns `render_home_html` for any `shield://` URI subpath.
