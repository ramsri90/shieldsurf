use adblock::cosmetic_filter_cache::ProceduralOrActionFilter;
use adblock::resources::{MimeType, Resource, ResourceType};
use std::collections::HashSet;

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn text_res(name: &str, aliases: &[&str], mime: MimeType, body: &str) -> Resource {
    Resource {
        name: name.to_string(),
        aliases: aliases.iter().map(|s| s.to_string()).collect(),
        kind: ResourceType::Mime(mime),
        content: base64_encode(body.as_bytes()),
        dependencies: vec![],
        permission: Default::default(),
    }
}

fn scriptlet_res(name: &str, aliases: &[&str], template: &str) -> Resource {
    Resource {
        name: name.to_string(),
        aliases: aliases.iter().map(|s| s.to_string()).collect(),
        kind: ResourceType::Template,
        content: base64_encode(template.as_bytes()),
        dependencies: vec![],
        permission: Default::default(),
    }
}

/// Core uBlock Origin redirect & scriptlet resources compatible with `adblock-rust`.
pub fn builtin_ubo_resources() -> Vec<Resource> {
    let gif_1x1 = "R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";
    let png_2x2 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAQAAADYv8WvAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    vec![
        text_res(
            "noop.js",
            &[
                "noopjs",
                "google-analytics_analytics.js",
                "google-analytics_ga.js",
                "googletagmanager_gtm.js",
                "googlesyndication_adsbygoogle.js",
                "googletagservices_gpt.js",
                "doubleclick_instream_ad_status.js",
                "amazon_ads.js",
                "scorecardresearch_beacon.js",
            ],
            MimeType::ApplicationJavascript,
            "(()=>{const n=()=>{};window.ga=window.ga||n;window.dataLayer=window.dataLayer||[];window.adsbygoogle=window.adsbygoogle||[];})();",
        ),
        text_res("noop.txt", &["empty"], MimeType::TextPlain, ""),
        text_res("noop.css", &[], MimeType::TextCss, ""),
        text_res(
            "noop.html",
            &["noopframe"],
            MimeType::TextHtml,
            "<!doctype html><html></html>",
        ),
        text_res("noop.json", &[], MimeType::ApplicationJson, "{}"),
        Resource {
            name: "1x1.gif".to_string(),
            aliases: vec!["1x1-transparent.gif".to_string()],
            kind: ResourceType::Mime(MimeType::ImageGif),
            content: gif_1x1.to_string(),
            dependencies: vec![],
            permission: Default::default(),
        },
        Resource {
            name: "2x2.png".to_string(),
            aliases: vec!["2x2-transparent.png".to_string(), "3x2.png".to_string()],
            kind: ResourceType::Mime(MimeType::ImagePng),
            content: png_2x2.to_string(),
            dependencies: vec![],
            permission: Default::default(),
        },
        scriptlet_res(
            "set-constant.js",
            &["set.js"],
            r#"(()=>{const prop='{{1}}';let val='{{2}}';if(val==='true')val=true;else if(val==='false')val=false;else if(val==='null')val=null;else if(val==='undefined')val=undefined;else if(val==='noopFunc')val=()=>{};else if(val==='trueFunc')val=()=>true;else if(val==='falseFunc')val=()=>false;else if(val==='emptyObj')val={};else if(val==='emptyArr')val=[];else if(/^\d+$/.test(val))val=Number(val);const parts=prop.split('.');if(parts.length===1){try{Object.defineProperty(window,parts[0],{get:()=>val,set:()=>{},configurable:true});}catch(_){}return;}const rootKey=parts[0];const subPath=parts.slice(1);const applySub=(obj)=>{let cur=obj;for(let i=0;i<subPath.length-1;i++){if(!cur||typeof cur!=='object')return;cur=cur[subPath[i]];}if(cur&&typeof cur==='object'){try{Object.defineProperty(cur,subPath[subPath.length-1],{get:()=>val,set:()=>{},configurable:true});}catch(_){}}};if(window[rootKey]&&typeof window[rootKey]==='object'){applySub(window[rootKey]);return;}const traps=window.__uboTraps||(window.__uboTraps={});if(!traps[rootKey]){traps[rootKey]=[];const prevDesc=Object.getOwnPropertyDescriptor(window,rootKey);let curVal=prevDesc&&prevDesc.get?undefined:window[rootKey];try{Object.defineProperty(window,rootKey,{configurable:true,get:()=>prevDesc&&prevDesc.get?prevDesc.get.call(window):curVal,set:(v)=>{if(v&&typeof v==='object'){for(const fn of traps[rootKey])fn(v);}if(prevDesc&&prevDesc.set)prevDesc.set.call(window,v);else curVal=v;}});}catch(_){}}traps[rootKey].push(applySub);})();"#,
        ),
        scriptlet_res(
            "abort-on-property-read.js",
            &["aopr.js"],
            r#"(()=>{const parts='{{1}}'.split('.');let obj=window;for(let i=0;i<parts.length-1;i++){if(!obj||typeof obj!=='object')return;obj=obj[parts[i]];}const leaf=parts[parts.length-1];try{Object.defineProperty(obj,leaf,{get(){throw new ReferenceError('uBO abort');},set(){},configurable:true});}catch(_){}})();"#,
        ),
        scriptlet_res(
            "abort-current-inline-script.js",
            &["acis.js"],
            r#"(()=>{const needle='{{2}}';const parts='{{1}}'.split('.');let obj=window;for(let i=0;i<parts.length-1;i++){if(!obj)return;obj=obj[parts[i]];}const leaf=parts[parts.length-1];const orig=obj[leaf];try{Object.defineProperty(obj,leaf,{get(){const s=document.currentScript;if(s&&(!needle||s.textContent.includes(needle)))throw new ReferenceError('uBO acis');return orig;},configurable:true});}catch(_){}})();"#,
        ),
        scriptlet_res(
            "json-prune.js",
            &["json-prune"],
            r#"(()=>{const paths='{{1}}'.split(/\s+/).filter(Boolean);if(!paths.length)return;const prune=(root)=>{if(!root||typeof root!=='object')return root;for(const p of paths){const segs=p.split('.');let cur=root;for(let i=0;i<segs.length-1&&cur&&typeof cur==='object';i++){cur=cur[segs[i]];}if(cur&&typeof cur==='object')delete cur[segs[segs.length-1]];}return root;};const origParse=JSON.parse;JSON.parse=function(...args){const res=origParse.apply(this,args);return prune(res);};})();"#,
        ),
        scriptlet_res(
            "json-prune-fetch-response.js",
            &["json-prune-fetch-response"],
            r#"(()=>{const paths='{{1}}'.split(/\s+/).filter(Boolean);if(!paths.length)return;const rawMatch=['{{3}}','{{4}}'].find(s=>s&&!s.startsWith('{{')&&s!=='propsToMatch');let urlTest=null;if(rawMatch){const pat=rawMatch.startsWith('url:')?rawMatch.slice(4):rawMatch;if(pat.startsWith('/')&&pat.lastIndexOf('/')>0){const last=pat.lastIndexOf('/');try{const re=new RegExp(pat.slice(1,last),pat.slice(last+1));urlTest=(u)=>re.test(u);}catch(_){}}else if(pat){urlTest=(u)=>u.includes(pat);}}const prune=(root)=>{let changed=false;if(!root||typeof root!=='object')return false;for(const p of paths){const segs=p.split('.');let cur=root;for(let i=0;i<segs.length-1&&cur&&typeof cur==='object';i++){cur=cur[segs[i]];}const leaf=segs[segs.length-1];if(cur&&typeof cur==='object'&&leaf in cur){delete cur[leaf];changed=true;}}return changed;};const origFetch=window.fetch;window.fetch=async function(...args){const reqUrl=typeof args[0]==='string'?args[0]:(args[0]&&args[0].url)||'';const resp=await origFetch.apply(this,args);if(urlTest&&!urlTest(reqUrl))return resp;const ct=resp.headers.get('content-type')||'';if(!ct.includes('json'))return resp;try{const data=await resp.clone().json();if(!prune(data))return resp;const h=new Headers(resp.headers);h.delete('content-encoding');h.delete('content-length');const out=new Response(JSON.stringify(data),{status:resp.status,statusText:resp.statusText,headers:h});try{Object.defineProperty(out,'url',{value:resp.url});}catch(_){}return out;}catch(_){return resp;}};})();"#,
        ),
        scriptlet_res(
            "no-xhr-if.js",
            &["no-xhr-if"],
            r#"(()=>{const needle='{{1}}';const origOpen=XMLHttpRequest.prototype.open;XMLHttpRequest.prototype.open=function(method,url){if(needle&&String(url).includes(needle)){this.__uboBlock=true;}return origOpen.apply(this,arguments);};const origSend=XMLHttpRequest.prototype.send;XMLHttpRequest.prototype.send=function(){if(this.__uboBlock){try{Object.defineProperty(this,'readyState',{value:4});Object.defineProperty(this,'status',{value:200});Object.defineProperty(this,'responseText',{value:''});}catch(_){}return;}return origSend.apply(this,arguments);};})();"#,
        ),
        scriptlet_res(
            "no-fetch-if.js",
            &["no-fetch-if"],
            r#"(()=>{const needle='{{1}}';const origFetch=window.fetch;window.fetch=function(input){const u=typeof input==='string'?input:(input&&input.url)||'';if(needle&&u.includes(needle))return Promise.resolve(new Response('',{status:200}));return origFetch.apply(this,arguments);};})();"#,
        ),
        scriptlet_res(
            "nobab.js",
            &["bab-defuser.js"],
            r#"(()=>{const oST=window.setTimeout;window.setTimeout=function(fn,d){if(typeof fn==='string'&&fn.includes('bab'))return 0;if(typeof fn==='function'&&fn.toString().includes('BlockAdBlock'))return 0;return oST.apply(this,arguments);};})();"#,
        ),
        scriptlet_res(
            "noeval.js",
            &[],
            r#"(()=>{window.eval=function(){throw new Error('eval blocked by uBO');};})();"#,
        ),
        scriptlet_res(
            "nowebrtc.js",
            &[],
            r#"(()=>{window.RTCPeerConnection=undefined;window.webkitRTCPeerConnection=undefined;})();"#,
        ),
        scriptlet_res(
            "prevent-setTimeout.js",
            &["no-setTimeout-if.js", "nostif.js"],
            r#"(()=>{const needle='{{1}}';const o=window.setTimeout;window.setTimeout=function(fn,d){const s=String(fn);if(!needle||s.includes(needle))return 0;return o.apply(this,arguments);};})();"#,
        ),
        scriptlet_res(
            "prevent-setInterval.js",
            &["no-setInterval-if.js"],
            r#"(()=>{const needle='{{1}}';const o=window.setInterval;window.setInterval=function(fn,d){const s=String(fn);if(!needle||s.includes(needle))return 0;return o.apply(this,arguments);};})();"#,
        ),
        scriptlet_res(
            "remove-attr.js",
            &["ra.js"],
            r#"(()=>{const attr='{{1}}';const sel='{{2}}'||'['+attr+']';const run=()=>document.querySelectorAll(sel).forEach(el=>el.removeAttribute(attr));run();new MutationObserver(run).observe(document.documentElement,{childList:true,subtree:true});})();"#,
        ),
        scriptlet_res(
            "remove-class.js",
            &["rc.js"],
            r#"(()=>{const cls='{{1}}';const sel='{{2}}'||'.'+cls;const run=()=>document.querySelectorAll(sel).forEach(el=>el.classList.remove(cls));run();new MutationObserver(run).observe(document.documentElement,{childList:true,subtree:true});})();"#,
        ),
    ]
}

/// Document-start YouTube uBlock scriptlet: strips `adPlacements`, `playerAds`, `adSlots`
/// from `ytInitialPlayerResponse`, `JSON.parse`, `fetch`, and `XMLHttpRequest`, hides
/// promoted/ad feed slots, and auto-skips any residual in-player ad overlay/stream.
pub fn youtube_adblock_userscript() -> &'static str {
    r#"(()=>{
if(window.__shieldYtAdblockActive)return;
window.__shieldYtAdblockActive=true;

const AD_KEYS=['adPlacements','playerAds','adSlots','adBreakHeartbeatParams'];
// 1. Strip ad keys cleanly without blocking normal YouTube player initialization
const stripAds=(obj)=>{
  if(!obj||typeof obj!=='object')return obj;
  for(const k of AD_KEYS){
    if(k in obj){try{delete obj[k];}catch(_){}}
  }
  if(obj.playerResponse&&typeof obj.playerResponse==='object'){
    stripAds(obj.playerResponse);
  }
  if(Array.isArray(obj)){
    for(let i=0;i<obj.length;i++)stripAds(obj[i]);
  }
  return obj;
};

// 1b. Safely intercept ytInitialPlayerResponse at document-start without clobbering videoDetails/streamingData
if(!window.__shieldYtTrap){
  window.__shieldYtTrap=true;
  let _ytPr=window.ytInitialPlayerResponse;
  if(_ytPr&&typeof _ytPr==='object')stripAds(_ytPr);
  try{
    Object.defineProperty(window,'ytInitialPlayerResponse',{
      configurable:true,
      get(){return _ytPr;},
      set(v){
        if(v&&typeof v==='object')stripAds(v);
        _ytPr=v;
      }
    });
  }catch(_){}
}

// 2. Intercept JSON.parse for inline & dynamic player payloads
const origParse=JSON.parse;
JSON.parse=function(...args){
  const res=origParse.apply(this,args);
  if(res&&typeof res==='object'){
    if('adPlacements'in res||'playerAds'in res||'adSlots'in res||'playerResponse'in res){
      stripAds(res);
    }
  }
  return res;
};

// 3. Intercept fetch responses (/youtubei/v1/player, /get_watch, /next) safely
const origFetch=window.fetch;
if(origFetch){
  window.fetch=async function(input,init){
    const url=typeof input==='string'?input:(input&&input.url)||'';
    const resp=await origFetch.apply(this,arguments);
    if(/\/youtubei\/v1\/(player|get_watch|next|reel\/reel_watch_sequence)/.test(url)){
      try{
        const text=await resp.clone().text();
        const data=origParse(text);
        stripAds(data);
        const h=new Headers(resp.headers);
        h.delete('content-encoding');
        h.delete('content-length');
        const out=new Response(JSON.stringify(data),{status:resp.status,statusText:resp.statusText,headers:h});
        try{Object.defineProperty(out,'url',{value:resp.url});}catch(_){}
        return out;
      }catch(_){}
    }
    return resp;
  };
}

// 4. Intercept XMLHttpRequest responses for player API safely
const origOpen=XMLHttpRequest.prototype.open;
XMLHttpRequest.prototype.open=function(method,url){
  this.__shieldUrl=String(url||'');
  return origOpen.apply(this,arguments);
};
const origDesc=Object.getOwnPropertyDescriptor(XMLHttpRequest.prototype,'responseText');
if(origDesc&&origDesc.get){
  Object.defineProperty(XMLHttpRequest.prototype,'responseText',{
    configurable:true,
    get(){
      if(this.responseType&&this.responseType!=='text')return origDesc.get.call(this);
      const raw=origDesc.get.call(this);
      if(this.__shieldUrl&&/\/youtubei\/v1\/(player|get_watch|next)/.test(this.__shieldUrl)&&raw){
        try{
          const d=origParse(raw);
          stripAds(d);
          return JSON.stringify(d);
        }catch(_){}
      }
      return raw;
    }
  });
}

// 5. Fallback player ad-skipper + CSS hiding for promoted cards
const injectStyle=()=>{
  if(document.getElementById('shield-yt-css'))return;
  const st=document.createElement('style');
  st.id='shield-yt-css';
  st.textContent=`
    ytd-ad-slot-renderer,
    ytd-in-feed-ad-layout-renderer,
    ytd-promoted-sparkles-web-renderer,
    ytd-display-ad-renderer,
    ytd-banner-promo-renderer,
    ytd-statement-banner-renderer,
    ytd-companion-slot-renderer,
    ytd-player-legacy-desktop-watch-ads-renderer,
    #masthead-ad,
    #player-ads,
    .ytp-ad-module,
    .ytp-ad-overlay-container,
    .ytp-ad-message-container,
    ytd-mealbar-promo-renderer { display: none !important; }
  `;
  (document.head||document.documentElement).appendChild(st);
};

const skipResidualAd=()=>{
  const player=document.getElementById('movie_player');
  if(!player)return;
  if(player.classList.contains('ad-showing')||player.classList.contains('ad-interrupting')){
    const skipBtn=document.querySelector('.ytp-ad-skip-button,.ytp-ad-skip-button-modern,.ytp-skip-ad-button');
    if(skipBtn)skipBtn.click();
    const v=player.querySelector('video');
    if(v&&v.readyState>=2&&isFinite(v.duration)&&v.duration>0&&v.duration<300){
      v.muted=true;
      v.currentTime=Math.max(0,v.duration-0.1);
    }
  }
};

const startObserver=()=>{
  injectStyle();
  skipResidualAd();
  const root=document.documentElement||document.body;
  if(root){
    new MutationObserver(()=>{injectStyle();skipResidualAd();}).observe(root,{childList:true,subtree:true,attributes:true,attributeFilter:['class']});
  }
};
if(document.readyState==='loading'){
  document.addEventListener('DOMContentLoaded',startObserver,{once:true});
}else{
  startObserver();
}
})();"#
}

/// Separates `procedural_actions` into pure CSS style rules and JS procedural filters
/// (`:has-text()`, `:upward()`, `:remove()`, etc.).
pub fn split_procedural_actions(actions: &HashSet<String>) -> (String, String) {
    let mut css = String::new();
    let mut js_rules = Vec::new();

    for raw in actions {
        let Ok(parsed) = serde_json::from_str::<ProceduralOrActionFilter>(raw) else {
            continue;
        };
        if let Some((selector, style)) = parsed.as_css() {
            css.push_str(&selector);
            css.push_str(" { ");
            css.push_str(&style);
            css.push_str(" }\n");
        } else {
            js_rules.push(raw.clone());
        }
    }

    if js_rules.is_empty() {
        return (css, String::new());
    }

    let rules_json = serde_json::to_string(&js_rules).unwrap_or_else(|_| "[]".to_string());
    let script = format!(
        r#"(()=>{{
const rawRules={rules_json};
const apply=()=>{{
  for(const r of rawRules){{
    let f;try{{f=JSON.parse(r);}}catch(_){{continue;}}
    if(!f.selector||!f.selector.length)continue;
    let els=[];
    const first=f.selector[0];
    if(first.type==='css-selector'){{
      try{{els=Array.from(document.querySelectorAll(first.arg));}}catch(_){{continue;}}
    }}else{{continue;}}
    for(let i=1;i<f.selector.length;i++){{
      const op=f.selector[i];
      if(op.type==='has-text'){{
        els=els.filter(el=>(el.textContent||'').includes(op.arg));
      }}else if(op.type==='min-text-length'){{
        const min=parseInt(op.arg,10)||0;
        els=els.filter(el=>(el.textContent||'').length>=min);
      }}else if(op.type==='upward'){{
        const n=parseInt(op.arg,10);
        if(!isNaN(n)){{
          els=els.map(el=>{{let c=el;for(let k=0;k<n&&c;k++)c=c.parentElement;return c;}}).filter(Boolean);
        }}else{{
          els=els.map(el=>el.closest(op.arg)).filter(Boolean);
        }}
      }}
    }}
    for(const el of els){{
      if(f.action&&f.action.type==='remove'){{el.remove();}}
      else if(f.action&&f.action.type==='style'){{el.style.cssText+=';'+f.action.arg;}}
      else{{el.style.setProperty('display','none','important');}}
    }}
  }}
}};
apply();
const targetRoot=document.documentElement||document.body;
if(targetRoot){{new MutationObserver(apply).observe(targetRoot,{{childList:true,subtree:true}});}}
else{{document.addEventListener('DOMContentLoaded',()=>{{apply();const r=document.documentElement||document.body;if(r)new MutationObserver(apply).observe(r,{{childList:true,subtree:true}});}},{{once:true}});}}
}})();"#,
    );

    (css, script)
}

/// Returns interactive uBlock Origin Element Picker JS that highlights hovered DOM elements
/// and posts a generated uBO cosmetic rule to `window.webkit.messageHandlers.uboPicker`.
pub fn element_picker_script() -> &'static str {
    r#"(()=>{
if(window.__shieldUboPickerActive)return;
window.__shieldUboPickerActive=true;
const box=document.createElement('div');
box.style.cssText='position:fixed;pointer-events:none;z-index:2147483647;background:rgba(255,107,53,0.22);border:2px solid #ff6b35;box-sizing:border-box;';
document.documentElement.appendChild(box);
const banner=document.createElement('div');
banner.textContent='uBO Element Picker: Click any element to block it permanently (Esc to cancel)';
banner.style.cssText='position:fixed;top:10px;left:50%;transform:translateX(-50%);z-index:2147483647;background:#171c26;color:#fff;padding:8px 14px;border:1px solid #ff6b35;border-radius:8px;font:13px system-ui,sans-serif;pointer-events:none;';
document.documentElement.appendChild(banner);
let target=null;
const cleanup=()=>{
  window.__shieldUboPickerActive=false;
  box.remove();banner.remove();
  document.removeEventListener('mousemove',onMove,true);
  document.removeEventListener('click',onClick,true);
  document.removeEventListener('keydown',onKey,true);
};
const selectorFor=(el)=>{
  if(el.id)return '#'+CSS.escape(el.id);
  const cls=Array.from(el.classList||[]).filter(c=>c&&!c.includes(':')).slice(0,2);
  if(cls.length)return el.tagName.toLowerCase()+'.'+cls.map(c=>CSS.escape(c)).join('.');
  return el.tagName.toLowerCase();
};
const onMove=(e)=>{
  const el=document.elementFromPoint(e.clientX,e.clientY);
  if(!el||el===box||el===banner||el===document.documentElement||el===document.body)return;
  target=el;
  const r=el.getBoundingClientRect();
  box.style.left=r.left+'px';box.style.top=r.top+'px';
  box.style.width=r.width+'px';box.style.height=r.height+'px';
};
const onClick=(e)=>{
  e.preventDefault();e.stopPropagation();
  if(target){
    const rule=location.hostname+'##'+selectorFor(target);
    target.style.setProperty('display','none','important');
    if(window.webkit&&window.webkit.messageHandlers&&window.webkit.messageHandlers.uboPicker){
      window.webkit.messageHandlers.uboPicker.postMessage(rule);
    }else if(window.chrome&&window.chrome.webview){
      window.chrome.webview.postMessage(JSON.stringify({type:'uboPicker',selector:rule}));
    }
  }
  cleanup();
};
const onKey=(e)=>{if(e.key==='Escape')cleanup();};
document.addEventListener('mousemove',onMove,true);
document.addEventListener('click',onClick,true);
document.addEventListener('keydown',onKey,true);
})();"#
}
