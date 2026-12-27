//! Protection de la vie privée : traqueurs connus, et passage forcé en HTTPS.

use std::{
    collections::HashSet,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};

/// Requêtes bloquées depuis l'ouverture de Ferrox.
pub static BLOCKED: AtomicU32 = AtomicU32::new(0);
/// Sites que l'utilisateur a accepté d'ouvrir sans chiffrement, jusqu'à la fermeture.
pub static PLAIN: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// Régies, mesure d'audience et enregistreurs de session. Aucun n'est nécessaire pour lire un site ou s'y
/// connecter : les domaines de connexion (accounts.google.com, connect.facebook.net…) sont absents exprès.
///
/// shortcut: liste courte et figée, qui ne remplace pas EasyList. Installer uBlock Origin Lite dans
/// Réglages, Extensions pour un vrai bloqueur de publicités.
#[rustfmt::skip]
const TRACKERS: [&str; 96] = [
    "2mdn.net", "33across.com", "addthis.com", "adform.net", "adition.com", "adnxs.com", "adroll.com", "adsafeprotected.com",
    "adsrvr.org", "adtechus.com", "agkn.com", "amazon-adsystem.com", "amplitude.com", "appsflyer.com", "atdmt.com", "ats.rlcdn.com",
    "bat.bing.com", "bidswitch.net", "bizible.com", "bluekai.com", "bounceexchange.com", "branch.io", "braze.com", "casalemedia.com",
    "chartbeat.com", "chartbeat.net", "clarity.ms", "clicktale.net", "comscore.com", "contentsquare.net", "crazyegg.com", "criteo.com",
    "criteo.net", "crwdcntrl.net", "demdex.net", "dotomi.com", "doubleclick.net", "doubleverify.com", "effectivemeasure.net", "everesttech.net",
    "exelator.com", "eyeota.net", "flashtalking.com", "fullstory.com", "google-analytics.com", "googleadservices.com", "googlesyndication.com", "gumgum.com",
    "heap.io", "heapanalytics.com", "hotjar.com", "id5-sync.com", "imrworldwide.com", "indexww.com", "inspectlet.com", "krxd.net",
    "kissmetrics.com", "lijit.com", "liveintent.com", "liveramp.com", "logrocket.com", "lytics.io", "mathtag.com", "media.net",
    "mixpanel.com", "moatads.com", "mookie1.com", "mouseflow.com", "mxpnl.com", "nr-data.net", "omtrdc.net", "openx.net",
    "outbrain.com", "permutive.com", "pubmatic.com", "quantcount.com", "quantserve.com", "rlcdn.com", "rubiconproject.com", "scorecardresearch.com",
    "segment.io", "serving-sys.com", "sharethis.com", "sharethrough.com", "smartadserver.com", "smartlook.com", "statcounter.com", "taboola.com",
    "tapad.com", "teads.tv", "tremorhub.com", "tribalfusion.com", "turn.com", "xiti.com", "yieldmo.com", "zedo.com",
];

fn host(url: &str) -> &str {
    crate::nav::host(url).split(':').next().unwrap_or_default()
}

fn inside(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Un traqueur appelé depuis un autre site que le sien.
pub fn is_tracker(url: &str, page: &str) -> bool {
    let target = host(url);
    let domain = TRACKERS.iter().find(|d| inside(target, d));
    domain.is_some_and(|d| !page.is_empty() && !inside(host(page), d))
}

/// Adresse chiffrée équivalente, si la page ne l'est pas et devrait l'être.
pub fn upgrade(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://")?;
    let host = host(url);
    let local = host.is_empty()
        || !host.contains('.')
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || host.starts_with('[');
    let port = rest.split(['/', '?', '#']).next()?.contains(':');
    (!local && !port && !PLAIN.lock().expect("exceptions").contains(host)).then(|| format!("https://{rest}"))
}

pub fn allow_plain(url: &str) {
    PLAIN.lock().expect("exceptions").insert(host(url).into());
}

/// Site d'une liste écrite par l'utilisateur, un par ligne.
pub fn listed(url: &str, list: &str) -> bool {
    let host = host(url);
    let names = list.lines().map(|l| self::host(l.trim())).filter(|l| l.contains('.'));
    names.into_iter().any(|domain| inside(host, domain))
}

pub fn count() {
    BLOCKED.fetch_add(1, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackers_are_blocked_only_on_other_sites() {
        assert!(is_tracker("https://stats.g.doubleclick.net/x", "https://journal.fr/"));
        assert!(!is_tracker("https://www.hotjar.com/app.js", "https://hotjar.com/"));
        assert!(!is_tracker("https://notdoubleclick.net/", "https://journal.fr/"));
        assert!(!is_tracker("https://hotjar.com/", ""));
    }

    #[test]
    fn plain_sites_are_upgraded_but_not_the_local_network() {
        assert_eq!(upgrade("http://site.fr/a?b").as_deref(), Some("https://site.fr/a?b"));
        for keep in
            ["https://site.fr", "http://localhost/", "http://192.168.1.1/", "http://nas.local/", "http://site.fr:8080/"]
        {
            assert_eq!(upgrade(keep), None, "{keep}");
        }
        allow_plain("http://vieux.fr/x");
        assert_eq!(upgrade("http://vieux.fr/y"), None);
    }

    #[test]
    fn listed_sites_include_subdomains() {
        let list = "https://www.youtube.com/\nx.com\n\nabc";
        assert!(listed("https://m.youtube.com/watch", list) && listed("https://x.com/", list));
        assert!(!listed("https://netflix.com/", list) && !listed("https://abc/", list));
    }
}
