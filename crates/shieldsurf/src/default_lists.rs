use crate::config::FilterListConfig;

pub fn default_filter_lists() -> Vec<FilterListConfig> {
    vec![
        FilterListConfig {
            id: "ublock_filters".to_string(),
            name: "uBlock Origin – Filters".to_string(),
            url: "https://ublockorigin.github.io/uAssets/filters/filters.txt".to_string(),
            enabled: true,
            rule_count: 0,
            last_updated: None,
        },
        FilterListConfig {
            id: "ublock_privacy".to_string(),
            name: "uBlock Origin – Privacy".to_string(),
            url: "https://ublockorigin.github.io/uAssets/filters/privacy.txt".to_string(),
            enabled: true,
            rule_count: 0,
            last_updated: None,
        },
        FilterListConfig {
            id: "ublock_badware".to_string(),
            name: "uBlock Origin – Badware Risks".to_string(),
            url: "https://ublockorigin.github.io/uAssets/filters/badware.txt".to_string(),
            enabled: true,
            rule_count: 0,
            last_updated: None,
        },
        FilterListConfig {
            id: "ublock_quick_fixes".to_string(),
            name: "uBlock Origin – Quick Fixes".to_string(),
            url: "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt".to_string(),
            enabled: true,
            rule_count: 0,
            last_updated: None,
        },
        FilterListConfig {
            id: "ublock_unbreak".to_string(),
            name: "uBlock Origin – Unbreak".to_string(),
            url: "https://ublockorigin.github.io/uAssets/filters/unbreak.txt".to_string(),
            enabled: true,
            rule_count: 0,
            last_updated: None,
        },
        FilterListConfig {
            id: "easylist".to_string(),
            name: "EasyList (Ads)".to_string(),
            url: "https://easylist.to/easylist/easylist.txt".to_string(),
            enabled: true,
            rule_count: 0,
            last_updated: None,
        },
        FilterListConfig {
            id: "easyprivacy".to_string(),
            name: "EasyPrivacy (Trackers)".to_string(),
            url: "https://easylist.to/easylist/easyprivacy.txt".to_string(),
            enabled: true,
            rule_count: 0,
            last_updated: None,
        },
        FilterListConfig {
            id: "peter_lowe".to_string(),
            name: "Peter Lowe's Ad & Tracking Server List".to_string(),
            url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext".to_string(),
            enabled: true,
            rule_count: 0,
            last_updated: None,
        },
    ]
}

/// Built-in baseline uBlock Origin / EasyList ruleset bundled directly in the binary
/// so network blocking, $redirect=noopjs, cosmetic hiding, and +js() scriptlets work
/// immediately offline with minimal memory overhead.
pub const BUNDLED_BASELINE_RULES: &str = r#"! Title: ShieldSurf Built-in uBlock Origin Compatible Baseline
! Network Ad, Redirect & Tracker Rules (uBO / ABP syntax)
||pagead2.googlesyndication.com/pagead/js/adsbygoogle.js$script,redirect=noopjs
||googletagmanager.com/gtm.js$script,redirect=noopjs
||google-analytics.com/analytics.js$script,redirect=noopjs
||googletagservices.com/tag/js/gpt.js$script,redirect=noopjs
||doubleclick.net^
||googlesyndication.com^
||googleadservices.com^
||googletagservices.com^
||googletagmanager.com^
||google-analytics.com^
||analytics.google.com^
||adservice.google.com^
||pagead2.googlesyndication.com^
||tpc.googlesyndication.com^
||ads.pubmatic.com^
||pubmatic.com^$third-party
||rubiconproject.com^$third-party
||openx.net^$third-party
||adnxs.com^$third-party
||criteo.com^$third-party
||criteo.net^$third-party
||outbrain.com^$third-party
||taboola.com^$third-party
||revcontent.com^$third-party
||mgid.com^$third-party
||zergnet.com^$third-party
||amazon-adsystem.com^$third-party
||ads-twitter.com^
||analytics.twitter.com^
||static.ads-twitter.com^
||connect.facebook.net/en_US/fbevents.js$script
||connect.facebook.net^$third-party,script
||pixel.facebook.com^
||an.facebook.com^
||analytics.tiktok.com^
||ads.tiktok.com^
||ads.linkedin.com^
||px.ads.linkedin.com^
||snap.licdn.com^$third-party
||bat.bing.com^
||ads.yahoo.com^
||advertising.com^
||adroll.com^
||scorecardresearch.com^
||quantserve.com^
||quantcount.com^
||chartbeat.com^
||chartbeat.net^
||hotjar.com^$third-party
||static.hotjar.com^
||script.hotjar.com^
||mixpanel.com^$third-party
||cdn.mxpnl.com^
||segment.io^$third-party
||segment.com^$third-party
||cdn.segment.com^
||amplitude.com^$third-party
||cdn.amplitude.com^
||heapanalytics.com^
||fullstory.com^$third-party
||rs.fullstory.com^
||logrocket.io^$third-party
||mouseflow.com^
||crazyegg.com^
||luckyorange.com^
||clarity.ms^$third-party
||omtrdc.net^
||demdex.net^
||2o7.net^
||krxd.net^
||bluekai.com^
||exelator.com^
||rlcdn.com^
||liadm.com^
||id5-sync.com^
||tapad.com^
||sharethrough.com^
||triplelift.com^
||casalemedia.com^
||indexww.com^
||bidswitch.net^
||smartadserver.com^
||media.net^$third-party
||yieldmo.com^
||33across.com^
||sovrn.com^
||lijit.com^
||spotxchange.com^
||teads.tv^$third-party
||moatads.com^
||doubleverify.com^
||adsafeprotected.com^
||adform.net^
||mediamath.com^
||mathtag.com^
||turn.com^
||tapjoy.com^
||applovin.com^
||unityads.unity3d.com^
||vungle.com^
||inmobi.com^
||flurry.com^
||branch.io^$third-party
||app.link^$third-party
||appsflyer.com^
||adjust.com^
||kochava.com^
||singular.net^
||adcolony.com^
||chartboost.com^
||propellerads.com^
||popads.net^
||popcash.net^
||exoclick.com^
||juicyads.com^
||trafficjunky.net^
||adsterra.com^
||hilltopads.net^
||onclickalgo.com^
||skimresources.com^$third-party
||viglink.com^$third-party
||narrativ.com^$third-party
||awin1.com^$third-party
||cj.com^$third-party
||emjcd.com^
||impactradius-event.com^
||pardot.com^$third-party
||marketo.net^$third-party
||mktoresp.com^
||hubspot.com/hs-script-loader$script,third-party
||js.hs-analytics.net^
||js.hs-banner.com^
||track.hubspot.com^
||cookiebot.com^$third-party
||cookielaw.org^$third-party
||cdn.cookielaw.org^
||trustarc.com^$third-party
||consent.trustarc.com^
||consensu.org^
||quantcast.mgr.consensu.org^
||adobedtm.com^
||assets.adobedtm.com^
||newrelic.com^$third-party
||js-agent.newrelic.com^
||bam.nr-data.net^
||sentry.io/api/$xmlhttprequest,third-party
||browser.sentry-cdn.com^$third-party
||bugsnag.com^$third-party
||rollbar.com^$third-party
||cdn.onesignal.com^$third-party
||onesignal.com^$third-party
||pushengage.com^
||gravitec.net^
||webpushs.com^
||ads.reddit.com^
||alb.reddit.com^
||events.redditmedia.com^
||pixel.redditmedia.com^
||ads.pinterest.com^
||ct.pinterest.com^
||trk.pinterest.com^
||ads-api.tiktok.com^
||tr.snapchat.com^
||sc-static.net^$third-party
||ads.youtube.com^
||youtube.com/api/stats/ads$xmlhttprequest
||youtube.com/pagead/
||youtube.com/ptracking
||googlevideo.com/videoplayback?*oad=
||doubleclick.net/pagead/
||google.com/pagead/
||google.com/ads/
||yandex.ru/ads/
||an.yandex.ru^
||mc.yandex.ru^
||top-fwz1.mail.ru^
||ad.mail.ru^
||serving-sys.com^
||flashtalking.com^
||sizmek.com^
||innovid.com^
||extreme-reach.io^
||eyeviewads.com^
||undertone.com^
||gumgum.com^
||kargo.com^
||nativo.com^
||connatix.com^
||primis.tech^
||aniview.com^
||cedexis.com^
||pingdom.net^$third-party
||rum.hlx.page^
||stats.wp.com^$third-party
||pixel.wp.com^$third-party
/ads.js$script,third-party
/adserver.
/adservice.
/pagead/
/doubleclick/
/sponsored/ads/
||*/gtag/js?$script,third-party
||*/gtm.js?$script,third-party
||*/analytics.js$script,third-party
||*/fbevents.js$script,third-party
||*/prebid.js$script,third-party
||*/gpt.js$script,third-party
! Cosmetic Filtering Rules (Hide empty ad slots & banners)
##.adsbygoogle
##ins.adsbygoogle
##[id^="div-gpt-ad"]
##[id^="google_ads_iframe"]
##[class*="ad-banner"]
##[class*="ad_banner"]
##.ad-container
##.ad-wrapper
##.ad-slot
##.ad-unit
##.ad-box
##.sponsored-post
##.sponsored-content
##.taboola-widget
##[id^="taboola-"]
##.OUTBRAIN
##[data-widget-id^="outbrain"]
##.mgid-widget
##amp-ad
##amp-embed[type="taboola"]
##amp-embed[type="outbrain"]
"#;
