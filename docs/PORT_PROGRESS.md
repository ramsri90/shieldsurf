# ShieldSurf Windows Port — Progress Log

- **Branch:** `windows-port` (baseline `91084a3` — "Add per-tab search engine selection and update private tab shortcut")
- **Phase status:** **Phase 1 (Foundation) — Multi-window private mode & `Ctrl+Tab` / `Ctrl+Shift+Tab` verified; awaiting user approval before Phase 2.**
- **Subagent definitions:** `.agents/agents/{auditor,core-engineer,webview-engineer,qa-reviewer}.md`

## Phase Checklist
- [x] **Phase 0 — Audit:** Repo read-only audit, feature inventory, portability map, architecture recommendation, risk register.
- [x] **Phase 1 — Foundation:** Target-gated `Cargo.toml`s & `adblock_webext`; shared interfaces (`app_core.rs`, `ipc::evaluate_request`); Windows backends (`config.rs`, `adblock_engine.rs` via `ureq`, `memory.rs` `Private WS`, `passwords.rs` DPAPI, `extensions.rs` path traversal fix + tests, `ubo_resources.rs` JS bridge); Win32 + WebView2 foundation (`win/mod.rs`, `runtime.rs`, `webview.rs`, `window.rs`), `WindowManager` multi-window private mode, `Ctrl+Tab` / `Ctrl+Shift+Tab`, panic hook (`%LOCALAPPDATA%\shieldsurf\crash.log`), multi-tab + multi-window `--smoke-test`, `--release` build, 24/24 unit tests.
- [ ] **Phase 2 — Adblock:** `WebResourceRequested` + CDP `Fetch`, redirects, `+js()` scriptlets, cosmetic/procedural filtering, element picker, Medium Mode, Block Remote Fonts, filter lists sync/editor/import.
- [ ] **Phase 3 — Search & Private Mode:** Brave/DuckDuckGo toolbar popover + Filter Lists & Settings dropdowns, `shield://home` search parity, remaining shortcuts (`Ctrl+F`, `Ctrl++`/`-`/`0`, `F12`), `IsInPrivateModeEnabled` profile isolation.
- [ ] **Phase 4 — Remaining Features:** Sleeping tabs, memory governor & live `Private WS` RAM monitor, DPAPI Password Manager UI, Bookmarks & History UI, Extensions UI, Downloads (`%USERPROFILE%\Downloads`), Find, Zoom, DevTools.
- [ ] **Phase 5 — Release:** Full test suite, `.github/workflows` (`windows-latest` + Linux), packaging (`.ico`, manifest, version resource), README Windows instructions, final parity report.

## Phase 1 Root Causes & Fixes
1. **New tab crash (`9a1045e`):** `AppWindow::open_tab` held `self.tabs.borrow_mut()` across `prev.set_visible(false)` (`SetIsVisible`), which synchronously dispatched `WM_SETFOCUS` -> `app.tabs.borrow()` -> `RefCell` double-borrow abort. Fixed by making `TabWebView` `Clone` (`Rc<TabCloseGuard>`) and `Controls` `Copy`, dropping all `RefCell` borrows before COM/Win32 calls.
2. **`Ctrl+Tab` / `Ctrl+Shift+Tab` failure:** `VK_TAB` was missing from `ShortcutAction` and `ShortcutAction::match_key`, so neither `AcceleratorKeyPressed` (page focus), `omnibox_subclass_proc` (omnibox focus), nor `run_message_loop` (window focus) intercepted `Ctrl+Tab` / `Ctrl+Shift+Tab`. Added `NextTab`/`PrevTab` to `ShortcutAction::match_key`, `cycle_tab_index` in `app_core.rs` with unit tests, and `\t` suppression on `Ctrl+Tab` in `omnibox_subclass_proc`.
3. **Private window isolation (Windows):** Added `WindowManager` so `Ctrl+Shift+N` and the toolbar `Private` button always open a new purple-styled private window (`is_private_window = true`, `IsInPrivateModeEnabled(true)`, private search engine, no history). New tabs, duplicated tabs, and `NewWindowRequested` links inside a private window stay private and inside that window; closing the last window of the app posts `WM_QUIT` without affecting other open windows.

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
