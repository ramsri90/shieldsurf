# ShieldSurf Windows Port — Progress Log

- **Branch:** `windows-port` (baseline `91084a3` — "Add per-tab search engine selection and update private tab shortcut")
- **Phase status:** **Phase 2 (Adblock) complete** — awaiting user approval before Phase 3.
- **Subagent definitions:** `.agents/agents/{auditor,core-engineer,webview-engineer,qa-reviewer}.md`

## Phase Checklist
- [x] **Phase 0 — Audit:** Repo read-only audit, feature inventory, portability map, architecture recommendation, risk register.
- [x] **Phase 1 — Foundation:** Target-gated `Cargo.toml`s & `adblock_webext`; shared interfaces (`app_core.rs`, `ipc::evaluate_request`); Windows backends (`config.rs`, `adblock_engine.rs`, `memory.rs` `Private WS`, `passwords.rs` DPAPI, `extensions.rs` path traversal fix + tests, `ubo_resources.rs` JS bridge); Win32 + WebView2 foundation (`win/mod.rs`, `runtime.rs`, `webview.rs`, `window.rs`), `WindowManager` multi-window private mode, `Ctrl+Tab` / `Ctrl+Shift+Tab`, panic hook (`%LOCALAPPDATA%\shieldsurf\crash.log`), `target="_blank"` & private cleanup verified.
- [x] **Phase 2 — Adblock:** Linux private-tab password prompt fix (`a37dc4d`); 5 shared-code bugfixes (`eb3b18c`: content-hash fingerprint, PSL 3p detection, real HTTP method, `estimate_rule_count` parity, JS+CSS unpacked extensions); single shared `adblock::Engine` across normal & private windows; `WebResourceRequested` network blocking + `$redirect` `data:` `IStream` responses + `Sec-GPC`/`DNT`; `AddScriptToExecuteOnDocumentCreated` + `ExecuteScript` cosmetic/procedural/scriptlets; Element Picker + validated `WebMessageReceived`; Shields & Filter Lists/Custom Rules/`.txt` import dialogs; failed download cache preservation; `--smoke-test` verified `blocked=6` on local test page.
- [ ] **Phase 3 — Search & Private Mode:** Brave/DuckDuckGo toolbar popover + Filter Lists & Settings dropdowns, `shield://home` search parity, remaining shortcuts (`Ctrl+F`, `Ctrl++`/`-`/`0`, `F12`).
- [ ] **Phase 4 — Remaining Features:** Sleeping tabs, memory governor & live `Private WS` RAM monitor, DPAPI Password Manager UI, Bookmarks & History UI, Extensions UI, Downloads (`%USERPROFILE%\Downloads`), Find, Zoom, DevTools.
- [ ] **Phase 5 — Release:** Full test suite, `.github/workflows` (`windows-latest` + Linux), packaging (`.ico`, manifest, version resource), README Windows instructions, final parity report.

## Phase 2 Notes: WebView2 Interception Limits
On Windows, `WebResourceRequested` (`COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL`) handles standard HTTP/HTTPS document, script, stylesheet, image, font, XHR/fetch, and media requests. Requests that `WebResourceRequested` (and CDP `Fetch` without full browser-level target attachment) cannot intercept or block:
1. Internal schemes (`shield://`, `about:`, `data:`, `blob:`, `edge:`, `chrome:`).
2. Edge/WebView2 runtime internal telemetry, component updater, and SmartScreen/browser-level background requests outside the `ICoreWebView2` page context.
3. WebSocket upgrade handshakes and certain Service Worker background fetches (unless CDP `Fetch.enable` is attached to each worker target).
