# ShieldSurf Windows Port — Progress Log

- **Branch:** `windows-port` (baseline `91084a3` — "Add per-tab search engine selection and update private tab shortcut")
- **Phase status:** **Phase 3 (Search & Private Mode) complete and verified**; **Phase 4 (Sleeping tabs, Memory, Passwords, Bookmarks, Extensions, Downloads) in progress** — Sleeping tabs implemented in `src/win/` and verified with release exe; remaining items pending.
- **Subagent definitions:** `.agents/agents/{auditor,core-engineer,webview-engineer,qa-reviewer}.md`

## Phase Checklist
- [x] **Phase 0 — Audit:** Repo read-only audit, feature inventory, portability map, architecture recommendation, risk register.
- [x] **Phase 1 — Foundation:** Target-gated `Cargo.toml`s & `adblock_webext`; shared interfaces (`app_core.rs`, `ipc::evaluate_request`); Windows backends (`config.rs`, `adblock_engine.rs`, `memory.rs` `Private WS`, `passwords.rs` DPAPI, `extensions.rs` path traversal fix + tests, `ubo_resources.rs` JS bridge); Win32 + WebView2 foundation (`win/mod.rs`, `runtime.rs`, `webview.rs`, `window.rs`), `WindowManager` multi-window private mode, `Ctrl+Tab` / `Ctrl+Shift+Tab`, panic hook (`%LOCALAPPDATA%\shieldsurf\crash.log`), `target="_blank"` & private cleanup verified.
- [x] **Phase 2 — Adblock:** Linux private-tab password prompt fix (`a37dc4d`); 5 shared-code bugfixes (`eb3b18c`: content-hash fingerprint, PSL 3p detection, real HTTP method, `estimate_rule_count` parity, JS+CSS unpacked extensions); single shared `adblock::Engine` across normal & private windows; `WebResourceRequested` network blocking + `$redirect` `data:` `IStream` responses + `Sec-GPC`/`DNT`; `AddScriptToExecuteOnDocumentCreated` + `ExecuteScript` cosmetic/procedural/scriptlets; Element Picker + validated `WebMessageReceived`; Shields & Filter Lists/Custom Rules/`.txt` import dialogs; failed download cache preservation; `--smoke-test` verified `blocked=6` on local test page.
- [x] **Phase 3 — Search & Private Mode:** Toolbar Search Engine selector (`Brave` / `DDG`, per normal/private window) with native Win32 radio dialog (normal + private × `Brave Search`/`DuckDuckGo` only) persisting to `config.json`; Settings/Filter Lists dropdown menu (`New Tab`, `New Private Window` `Ctrl+Shift+N`, `Search Engine...`, `Shields for This Site...`, `Filter Lists & Custom Rules...`, Find/Zoom/DevTools); Search Engine section inside the Filter Lists dialog; live re-render of open `shield://home` and cross-window toolbar sync on engine change; `shield://home` + omnibox search routing parity for normal and private tabs; shortcuts `Ctrl+F` (WebView2 native `ICoreWebView2Find`), `Ctrl++`/`Ctrl+-`/`Ctrl+0` (zoom `0.4..3.0`, step `0.1`), `F12` (DevTools).
- [x] **Phase 4 — Sleeping tabs:** Tab context menu "Sleep Tab" / "Sleep All Tabs" / "Duplicate Tab" / "Close Tab" (right-click on tab only). Click-to-wake sleeping tabs. Destroy WebView2 controller on sleep; URL/title/private flag preserved; never sleeps active tab. Accessible via main menu (Ctrl+Shift+S, Ctrl+Shift+A) and right-click context menu. Auto-sleep Off/1/5/15 minutes via Win32 timer (`auto_sleep_seconds` from config.json), per-tab idle tracking, fires every second. Sleeping tabs shown with distinct dark fill and "(sleeping)" suffix in tab strip.
- [ ] **Phase 5 — Release:** Full test suite, `.github/workflows` (`windows-latest` + Linux), packaging (`.ico`, manifest, version resource), README Windows instructions, final parity report.

## Phase 2 Verification Evidence (Windows WebView2)
- `cargo test -p shieldsurf`: **31 passed, 0 failed**; `cargo build --release -p shieldsurf --offline` succeeds.
- Isolated run (`SHIELDSURF_DATA_DIR` set to a temp dir, `SHIELDSURF_VERIFY_PHASE2=1`, `--smoke-test`, exit code 0):
  - `VERIFY_P2_PICKER normal_reload="none" private_in_mem="none" leaked_to_disk=false` — normal picker rule persists across reload; private window picker hides in-memory only and never writes to `config.json`.
  - `VERIFY_P2_MM_FONTS on_blocked=2 off_blocked=0` — Medium Mode (`3p-script`) and `block-remote-font` toggles take effect and revert.
  - `VERIFY_P2_SITE_TOGGLE off_blocked=0 on_blocked=1` — per-site shields toggle works.
  - `VERIFY_P2_LIVE_DL rules_before=229 rules_after=3801 result=Some(Ok(3572))` — live Peter Lowe filter list download + rebuild; fixed `ureq` TLS backend (`tls` + `native-tls` features) which previously failed with "no TLS backend is configured".
  - `VERIFY_P2_PROC_SCRIPTLET {"custom":"none","flag":42,"upward":"none","style":"6.66667px","removed":true}` — custom CSS, `set-constant` scriptlet, `:has-text`, `:upward`, `:style`, `:remove`.
  - `VERIFY_P2_WEBSOCKET server_received_handshake=true blocked_by_engine=false` — WebSocket limitation documented below.
- Restart run (same data dir, `SHIELDSURF_VERIFY_PHASE2=2`, `--smoke-test`, exit code 0): `VERIFY_P2_RESTART rules_on_restart=3807 pick_disp="none" custom_disp="none" priv_disp="block"` — downloaded rules, normal picker rule, and custom rule survive restart; private picker rule does not leak.
- Fixes made during verification: private element-picker non-persistence (`win/webview.rs`); `ubo_resources.rs` MutationObserver guarded for early document state; `config.rs` `SHIELDSURF_DATA_DIR` override for isolated verification; `ureq` TLS backend enabled.

## Phase 3 Verification Evidence (Windows WebView2)
- `cargo test -p shieldsurf`: **32 passed, 0 failed** (added `win::webview::tests::test_phase3_shortcuts`); `cargo build --release -p shieldsurf --offline` succeeds.
- Isolated run (`SHIELDSURF_DATA_DIR` temp dir, `SHIELDSURF_VERIFY_PHASE3=1`, `--smoke-test`, exit code 0):
  - `VERIFY_P3_ENGINES ddg_omnibox=https://duckduckgo.com/?q=rust+browser+adblock brave_omnibox=https://search.brave.com/search?q=rust+browser+adblock` — normal-tab omnibox uses `DuckDuckGo`, private-tab omnibox uses `Brave Search`; defaults are `Brave Search` for both and the toolbar Search button + Settings/Menu button exist.
  - `VERIFY_P3_SELECTION normal_btn=Brave normal_action=https://search.brave.com/search priv_btn=DDG priv_action=https://duckduckgo.com/` — switching normal/private engines persists to `config.json`, syncs labels across open normal and private windows, and re-renders `shield://home` for each mode.
  - `VERIFY_P3_ZOOM_FIND zoom_in=1.10 zoom_out=1.00 zoom_reset=1.00 find_ok=true` — zoom in/out/reset limits and native WebView2 Find start/stop succeed.
- Restart run (same data dir, `SHIELDSURF_VERIFY_PHASE3=2`, `--smoke-test`, exit code 0): `VERIFY_P3_RESTART normal_btn=Brave normal_action=https://search.brave.com/search priv_btn=DDG priv_action=https://duckduckgo.com/` — both per-mode engine selections survive restart and drive the toolbar, `shield://home`, and omnibox.
- Fixes made during verification: re-render open `shield://home` page on engine change; ASCII-safe toolbar labels (`Brave`/`DDG`) instead of Unicode glyphs that fail under non-UTF-8 Windows console encoding.

## Phase 2 Notes: WebView2 Interception Limits
On Windows, `WebResourceRequested` (`COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL`) handles standard HTTP/HTTPS document, script, stylesheet, image, font, XHR/fetch, and media requests. Requests that `WebResourceRequested` (and CDP `Fetch` without full browser-level target attachment) cannot intercept or block:
1. Internal schemes (`shield://`, `about:`, `data:`, `blob:`, `edge:`, `chrome:`).
2. Edge/WebView2 runtime internal telemetry, component updater, and SmartScreen/browser-level background requests outside the `ICoreWebView2` page context.
3. WebSocket upgrade handshakes and certain Service Worker background fetches (unless CDP `Fetch.enable` is attached to each worker target).

4. **Element picker on file:/// pages** — The `validate_web_message` function in `adblock_bridge.rs` requires the source URL to start with `http://` or `https://`, so the picker does not work on `file:///` pages. On a local HTTP test server (e.g., `python3 -m http.server 8888`), navigate to `http://localhost:8888/test-page.html` and the picker round-trip works: the rule is saved to `config.json` custom_rules and persists across restart. In a private window on HTTP, no rules are written to disk.
