# ShieldSurf Windows Port — Progress Log

- **Branch:** `windows-port` (created from baseline `91084a3` — "Add per-tab search engine selection and update private tab shortcut")
- **Phase status:** Phase 0 (Audit) **complete** — awaiting user approval before Phase 1 and before installing any system tools.
- **No source files modified** in Phase 0.
- **Subagent definitions created:** `.agents/agents/{auditor,core-engineer,webview-engineer,qa-reviewer}.md`

## Architecture Decision (Phase 0 Recommendation)
- **Recommended stack:** Raw Win32 (`windows` crate) + `webview2-com` (instead of `tao` + `wry`).
  - Reason: ShieldSurf requires `ICoreWebView2ControllerOptions::SetIsInPrivateModeEnabled`, full `WebResourceRequested` + response/header control, CDP `Fetch` domain, dynamic `AddScriptToExecuteOnDocumentCreated`, `AcceleratorKeyPressed` (`Ctrl+Shift+N` preemption), `DownloadStarting`, `BrowserProcessId` for process-tree RAM telemetry, clean controller teardown on tab sleep, and missing-WebView2 runtime prompt without admin rights — APIs that `wry` does not expose directly.
- **Chrome UI:** Native Win32 host window with dark-mode title bar (`DWMWA_USE_IMMERSIVE_DARK_MODE`), owner-drawn tab strip + toolbar, and native/lightweight dialogs to avoid paying ~30–60 MB RAM for a separate Chromium chrome renderer.
- **Shared interfaces (zero overlap before parallel edits):**
  - `ipc.rs`: pure-Rust `RequestDecision` + `evaluate_request(...)`; Unix socket server gated behind `#[cfg(unix)]`.
  - `app_core.rs`: extracted pure-Rust tab metadata, auto-sleep selector, list-sync/rebuild helpers, download path sanitizer.
  - `config.rs`: `#[cfg(windows)]` `%LOCALAPPDATA%\shieldsurf` + one-time import of legacy CWD `config.json`.
  - `memory.rs`: `MemoryStats` + `#[cfg(unix)]` `/proc` + `#[cfg(windows)]` `CreateToolhelp32Snapshot` / `GetProcessMemoryInfo` (private working set, labeled honestly).
  - `passwords.rs`: `#[cfg(windows)]` DPAPI encryption at rest with safe legacy plaintext migration.
  - `adblock_engine.rs`: `#[cfg(unix)]` `soup3` HTTP client + `#[cfg(windows)]` pure-Rust/WinHTTP client.
  - `win/`: Windows-only UI/WebView2 modules owned solely by `webview-engineer`.

## Phase Checklist
- [x] **Phase 0 — Audit:** Repo read-only audit, feature inventory, portability map, architecture recommendation, risk register.
- [ ] **Phase 1 — Foundation:** Prerequisites approved/installed; target-gate `Cargo.toml`s & `adblock_webext`; shared interfaces; Windows build, window, tabs, navigation, omnibox.
- [ ] **Phase 2 — Adblock:** Shared engine, `WebResourceRequested` + CDP `Fetch`, cosmetic/procedural filtering, scriptlets, element picker, Medium Mode, Block Remote Fonts, filter lists sync/editor/import.
- [ ] **Phase 3 — Search & Private Mode:** Brave/DuckDuckGo normal & private settings UI, `shield://home`, `Ctrl+Shift+N` & all shortcuts, `IsInPrivateModeEnabled` profile isolation.
- [ ] **Phase 4 — Remaining Features:** Sleeping tabs, memory governor & RAM monitor, DPAPI password manager, bookmarks & history, extensions, downloads, find, zoom, DevTools.
- [ ] **Phase 5 — Release:** Tests, `.github/workflows` (`windows-latest` + Linux), packaging (`.ico`, manifest, version resource, missing-runtime prompt), README update, final parity report.

## Known Baseline Bugs Found During Audit (Do Not Replicate on Windows)
1. `memory.rs:157-159` hardcodes `CacheModel::WebBrowser` and `tab.rs:38` hardcodes `set_enable_page_cache(true)` (ignoring `low_memory_mode`).
2. `passwords.rs:1-40` stores plaintext JSON (`passwords.json`, Unix `0o600` only).
3. `ui.rs:2853-2860` Password Manager Delete captures stale `idx` and doesn't rebuild the list.
4. `ui.rs:2351,2574` assign `w.engine = ...` directly instead of calling `set_engine(...)`, skipping `cosmetic_cache.clear()` and cache persistence.
5. `ui.rs:1859,2698,2841` pass unescaped strings to `set_markup(...)`.
6. `ui.rs:711-723` bookmarks bar never refreshes after `toggle_bookmark_active`.
7. `config.rs:88` `block_third_party_cookies` has no UI toggle in `ui.rs`.
8. `ui.rs:1934-1988` quick shield toggles save config without reloading or clearing cosmetic cache.
9. `ui.rs:1320-1356` password capture prompt fires in private tabs.
10. `extensions.rs:148-159` lacks path-traversal check; `L173-183` drops `css_bundle` if `js_bundle` is non-empty.
11. `ui.rs:1132` vs `2050`: `auto_sleep` skips `shield://` tabs while `Sleep All` sleeps them.
12. `adblock_engine.rs:165` `estimate_rule_count` drifts from `build_fresh` line counting.
13. `adblock_engine.rs:168-181` `compute_config_fingerprint` hashes byte length, not content hash.
14. `adblock_engine.rs:97` hardcodes `"get"` HTTP method.
15. `ipc.rs:180-192` uses suffix matching instead of eTLD+1 for third-party check.
16. `ui.rs:265-272` returns `render_home_html` for any `shield://` URI subpath.
17. `main.rs:41-44` (`--help`) omits `Ctrl++` / `Ctrl+-` / `Ctrl+0`.

## Environment Notes (Windows Host)
- `cargo`, `rustc`, and WSL distros are NOT currently installed.
- Before Phase 1 builds, user approval/installation is required for:
  - Rust stable (`x86_64-pc-windows-msvc`)
  - Visual Studio Build Tools 2022 (*Desktop development with C++* + Windows 10/11 SDK)
  - Verify Microsoft Edge WebView2 Runtime (Evergreen)
