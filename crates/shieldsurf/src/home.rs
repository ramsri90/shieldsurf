use crate::ipc::SharedShieldState;
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};

pub fn render_home_html(state: &Arc<RwLock<SharedShieldState>>, is_private: bool) -> String {
    let (total_blocked, bookmarks_html, search_action) = {
        let guard = state.read().unwrap();
        let blocked = guard.total_blocked.load(Ordering::Relaxed);
        let mut bm_html = String::new();
        let colors = [
            "#ef5350", "#52a3a3", "#42a5f5", "#66bb6a", "#ffa726", "#ab47bc", "#26c6da", "#ec407a",
        ];
        for (idx, bm) in guard.config.bookmarks.iter().take(5).enumerate() {
            let safe_title = html_escape(&bm.title);
            let safe_url = html_escape(&bm.url);
            let initial = bm
                .title
                .chars()
                .find(|c| c.is_alphanumeric())
                .unwrap_or('•')
                .to_uppercase()
                .to_string();
            let color = colors[idx % colors.len()];
            bm_html.push_str(&format!(
                r##"<a class="shortcut" href="{safe_url}" title="{safe_url}">
                  <div class="shortcut-badge" style="background:{color}22;color:{color};border-color:{color}44;">{initial}</div>
                  <div class="shortcut-label">{safe_title}</div>
                </a>"##
            ));
        }
        let search_action = guard
            .config
            .search_engine_for(is_private)
            .search_action_url();
        (blocked, bm_html, search_action)
    };

    // Brave Origin inspired NTP with the configured personal search engine
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>New Tab</title>
<style>
  :root {{
    color-scheme: dark;
    --bg: #070c0d;
    --card: rgba(16, 23, 24, 0.86);
    --border: rgba(82, 163, 163, 0.22);
    --text: #eef4f4;
    --muted: #8fa1a1;
    --focus: #52a3a3;
  }}
  * {{ box-sizing: border-box; }}
  body {{
    margin: 0;
    min-height: 100vh;
    background:
      radial-gradient(ellipse 110% 60% at 50% 108%, rgba(46, 120, 120, 0.22) 0%, rgba(16, 40, 44, 0.16) 40%, transparent 72%),
      radial-gradient(circle at 18% 22%, rgba(251, 188, 4, 0.05) 0%, transparent 40%),
      radial-gradient(circle at 82% 68%, rgba(251, 140, 0, 0.08) 0%, transparent 46%),
      linear-gradient(180deg, #050809 0%, #091011 58%, #0d1819 100%);
    color: var(--text);
    font-family: system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
    position: relative;
    overflow: hidden;
  }}
  .clock {{
    position: fixed;
    top: 28px;
    left: 34px;
    font-size: 46px;
    font-weight: 300;
    letter-spacing: -1px;
    color: rgba(242, 247, 247, 0.94);
    user-select: none;
  }}
  .clock span {{
    font-size: 16px;
    font-weight: 400;
    margin-left: 4px;
    color: rgba(242, 247, 247, 0.72);
    vertical-align: super;
  }}
  .center {{
    min-height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding-top: 76px;
  }}
  .shortcuts {{
    display: flex;
    align-items: flex-start;
    justify-content: center;
    gap: 14px;
    margin-bottom: 34px;
  }}
  .shortcut {{
    width: 82px;
    text-decoration: none;
    color: var(--text);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 6px 4px;
    border-radius: 10px;
  }}
  .shortcut:hover {{
    background: rgba(255, 255, 255, 0.07);
  }}
  .shortcut-badge {{
    width: 52px;
    height: 52px;
    border-radius: 14px;
    border: 1px solid transparent;
    background: rgba(28, 40, 40, 0.85);
    display: grid;
    place-items: center;
    font-size: 20px;
    font-weight: 600;
  }}
  .shortcut-label {{
    font-size: 11.5px;
    color: #dbe6e6;
    text-align: center;
    max-width: 78px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }}
  .search-form {{
    width: 100%;
    max-width: 440px;
    height: 44px;
    display: flex;
    align-items: center;
    gap: 10px;
    background: var(--card);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 10px;
    padding: 0 14px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.38);
  }}
  .search-form:focus-within {{
    border-color: var(--focus);
  }}
  .search-form input {{
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text);
    font-size: 14px;
  }}
  .search-form input::placeholder {{
    color: var(--muted);
  }}
  .logo-dot {{
    width: 20px;
    height: 20px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }}
  .logo-dot svg {{
    width: 20px;
    height: 20px;
    display: block;
  }}
  .footer-meta {{
    position: fixed;
    bottom: 14px;
    left: 18px;
    font-size: 11.5px;
    color: rgba(200, 218, 218, 0.55);
    user-select: none;
  }}
</style>
</head>
<body>
  <div class="clock" id="clk">--:--<span></span></div>

  <div class="center">
    <div class="shortcuts">{bookmarks_html}</div>

    <form class="search-form" action="{search_action}" method="GET">
      <div class="logo-dot">{logo_svg}</div>
      <input type="text" name="q" placeholder="Ask anything, find anything..." autofocus />
    </form>
  </div>

  <div class="footer-meta">{total_blocked} blocked</div>
  <script>
    function tick() {{
      const d = new Date();
      let h = d.getHours();
      const ampm = h >= 12 ? 'PM' : 'AM';
      h = h % 12 || 12;
      const m = String(d.getMinutes()).padStart(2, '0');
      document.getElementById('clk').innerHTML = h + ':' + m + '<span>' + ampm + '</span>';
    }}
    tick();
    setInterval(tick, 15000);
  </script>
</body>
</html>"##,
        total_blocked = total_blocked,
        bookmarks_html = bookmarks_html,
        search_action = search_action,
        logo_svg = include_str!("../../../assets/shieldsurf.svg"),
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
