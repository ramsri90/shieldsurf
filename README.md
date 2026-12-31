# ShieldSurf

An ultra-low-memory Rust web browser powered by **Brave's native Rust `adblock` engine** (`adblock-rust` / `adblock = "0.14"`) and **WebKit2GTK 4.1**.

## Why ShieldSurf Uses Minimal Memory

1. **Zero-Duplication Shared Adblock Engine**:
   Instead of loading EasyList/EasyPrivacy into every tab or WebKit WebProcess (which duplicates 30–100 MB+ per tab), ShieldSurf loads a **single** FlatBuffer-backed `adblock::Engine` in the main Rust process and exposes a sub-millisecond local Unix domain socket (`libadblock_webext.so`) to WebKit's `send-request` hook.
2. **Automatic & Manual Tab Hibernation (Sleeping Tabs)**:
   Background tabs automatically sleep after an idle timeout (configurable, default 5 minutes) or on demand via right-click / the Memory Saver menu. Their `WebViewSessionState` (back/forward history) is saved in Rust memory while the `WebView` and WebProcess are torn down to reclaim RAM.
3. **Aggressive WebKit Memory Pressure Governor**:
   Configures `WebKitMemoryPressureSettings` (`poll_interval`, conservative/strict/kill thresholds) and `CacheModel::DocumentViewer` with page cache and DNS prefetching disabled to keep JS heaps and decoded image caches small.
4. **On-Demand Hardware Acceleration & Tuned Settings**:
   Uses `HardwareAccelerationPolicy::OnDemand` with page cache, offline web application cache, and DNS prefetching disabled to avoid speculative allocations.
5. **Real-time `/proc` Memory Telemetry**:
   Live PSS memory monitor in the toolbar showing proportional physical RAM across Main UI + WebKit processes.

## uBlock Origin Compatibility & Privacy

- **Full uBlock Origin Filter Lists**: Ships with a built-in baseline ruleset offline and automatically syncs official `uAssets` lists (`uBlock filters`, `Privacy`, `Badware`, `Quick fixes`, `Unbreak`) + `EasyList`, `EasyPrivacy`, and `Peter Lowe's` in the background.
- **uBO Redirects, Scriptlets & Procedural Rules**: Supports `$redirect=noopjs` / `1x1.gif`, `+js(...)` scriptlets (`set-constant`, `abort-on-property-read`, `abort-current-inline-script`, `nobab`, `noeval`, `nowebrtc`, etc.), and procedural filters (`:has-text()`, `:upward()`, `:style()`, `:remove()`).
- **uBO Element Picker & Medium Mode**: Click **Block Element on Page (uBO Picker)** in the shield popover to pick any DOM element interactively, toggle **Block 3rd-Party Scripts (Medium Mode)** or **Block Remote Fonts**, or import existing uBlock `.txt` filter lists.
- **Personal Search Engine (Brave / DuckDuckGo)**: Choose your preferred search engine separately for **normal tabs** and **private tabs** from the **Search Engine** button in the toolbar or the **Filter Lists & Settings** dialog. Both the omnibox and the New Tab search box use the selected engine (defaults: Brave Search for both). Choices are persisted in `config.json` (`search_engine` and `private_search_engine`).
- **Native GTK3 HeaderBar & Downloads**: Native Linux client-side decorations with automatic downloads saved to `~/Downloads`.

## Search Engine

Choose a personal search engine independently for **normal tabs** and **private tabs**:

- **Brave Search** (default) — `https://search.brave.com/search?q=...`
- **DuckDuckGo** — `https://duckduckgo.com/?q=...`

Open the **Search Engine** popover from the toolbar (magnifying-glass icon), or use the **Search Engine** section in **Filter Lists & Settings**, to set **Normal Tab Search Engine** and **Private Tab Search Engine**. Both the omnibox and the New Tab search box follow the selected engine for the active tab, and both choices are saved in `config.json`.

## Build & Run

```bash
cargo build --release --workspace
./target/release/shieldsurf
```

(Make sure `libadblock_webext.so` stays in the same directory as the `shieldsurf` binary, which Cargo places in `target/debug/` or `target/release/` automatically.)

## Shortcuts

- `Ctrl+T` — New Tab
- `Ctrl+Shift+N` — New Private Window (Windows) / New Private Tab (Linux)
- `Ctrl+Tab` / `Ctrl+Shift+Tab` — Next / Previous Tab
- `Ctrl+W` — Close Tab
- `Ctrl+L` — Focus Omnibox
- `Ctrl+R` / `F5` — Reload
- `Ctrl+F` — Find in Page
- `Ctrl++` / `Ctrl+-` / `Ctrl+0` — Zoom
- `F12` — Web Inspector / DevTools
