//! Protection de la vie privée : traqueurs connus, et passage forcé en HTTPS.

use crate::store::{Session, write_bytes};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
    sync::{
        LazyLock, Mutex, RwLock,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};

/// Requêtes bloquées depuis l'ouverture de Ferrox.
pub static BLOCKED: AtomicU32 = AtomicU32::new(0);
/// Sites que l'utilisateur a accepté d'ouvrir sans chiffrement, jusqu'à la fermeture.
pub static PLAIN: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// Blocages pas encore comptés par l'interface : onglet, puis domaine.
pub static PENDING: LazyLock<Mutex<HashMap<u32, Counts>>> = LazyLock::new(Mutex::default);
/// Domaines de la liste ajoutée par l'utilisateur.
pub static EXTRA: LazyLock<RwLock<HashSet<String>>> = LazyLock::new(RwLock::default);
pub const LIST: &str = "liste-traqueurs.txt";
/// Taille d'une liste, au plus.
pub const MAX_LIST: usize = 16 << 20;

pub type Counts = BTreeMap<String, u32>;

/// Règles choisies pour un site.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// Ne rien bloquer ici.
    pub free: bool,
    pub mute: bool,
    /// Jamais mis en veille.
    pub awake: bool,
    /// Dossier de ses téléchargements ; vide : celui de Ferrox.
    pub folder: String,
}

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

/// Cookie d'un site ou d'un de ses sous-domaines ; celui d'un domaine parent sert aussi à d'autres sites.
pub fn belongs(domain: &str, site: &str) -> bool {
    inside(domain.trim_start_matches('.'), site)
}

/// Nom sous lequel les règles d'un site sont rangées.
pub fn site(url: &str) -> &str {
    let host = host(url);
    host.strip_prefix("www.").unwrap_or(host)
}

/// Domaine du traqueur, s'il est appelé depuis un autre site que le sien.
pub fn tracker(url: &str, page: &str) -> Option<String> {
    let target = host(url);
    let extra = EXTRA.read().expect("liste");
    let known = TRACKERS.iter().find(|d| inside(target, d)).copied().or_else(|| {
        // Du nom complet au domaine principal : « a.b.fr », « b.fr ».
        let mut name = target;
        while name.contains('.') && !extra.is_empty() {
            if extra.contains(name) {
                return Some(name);
            }
            name = name.split_once('.')?.1;
        }
        None
    })?;
    (!page.is_empty() && !inside(host(page), known)).then(|| known.to_owned())
}

/// Domaines d'une liste publiée. Trois écritures sont comprises : « domaine », « 0.0.0.0 domaine » et
/// « ||domaine^ ». Les autres règles (morceaux d'adresse, exceptions, masquage) sont laissées de côté :
/// les appliquer à moitié casserait des sites.
pub fn parse_list(text: &str) -> HashSet<String> {
    let domain = |line: &str| {
        let line = line.trim();
        let name = if let Some(rest) = line.strip_prefix("||") {
            rest.strip_suffix("^$third-party").or_else(|| rest.strip_suffix('^'))?
        } else {
            // « a.fr##.pub » masque un élément sur a.fr : ce n'est ni un commentaire, ni un domaine à bloquer.
            let mut words = line.split(" #").next()?.split_whitespace();
            match (words.next()?, words.next(), words.next()) {
                ("0.0.0.0" | "127.0.0.1", Some(name), None) => name,
                (name, None, _) => name,
                _ => return None,
            }
        };
        let valid = name.contains('.')
            && !name.starts_with('.')
            && !name.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
        valid.then(|| name.to_ascii_lowercase())
    };
    text.lines().filter_map(domain).collect()
}

pub fn load_list(dir: &Path) -> usize {
    let list = fs::read_to_string(dir.join(LIST)).map(|text| parse_list(&text)).unwrap_or_default();
    let count = list.len();
    *EXTRA.write().expect("liste") = list;
    count
}

/// Efface ce que Ferrox a promis de ne pas garder. À appeler une fois Chromium arrêté. Pas au lancement : un second
/// Ferrox ouvert par erreur effacerait les fichiers du premier.
pub fn wipe(dir: &Path, history: bool, data: bool) {
    let mut gone = Vec::new();
    let chromium = dir.join("Chromium/Default");
    if history {
        gone.extend(["historique.json", "telechargements.json", "temps.json", "protections.json"].map(|n| dir.join(n)));
        gone.extend(
            [
                "History",
                "History-journal",
                "Visited Links",
                "Favicons",
                "Favicons-journal",
                "Top Sites",
                "Top Sites-journal",
                "Sessions",
            ]
            .map(|n| chromium.join(n)),
        );
        let session = dir.join("session.json");
        if let Some(mut kept) = fs::read(&session).ok().and_then(|d| serde_json::from_slice::<Session>(&d).ok())
            && !kept.closed.is_empty()
        {
            kept.closed.clear();
            _ = serde_json::to_vec(&kept).map(|data| write_bytes(&session, &data));
        }
    }
    if data {
        gone.extend(
            [
                "Cookies",
                "Cookies-journal",
                "Network",
                "Cache",
                "Code Cache",
                "GPUCache",
                "Local Storage",
                "Session Storage",
                "Service Worker",
                "WebStorage",
                "File System",
                "blob_storage",
                "Shared Dictionary",
            ]
            .map(|n| chromium.join(n)),
        );
        // Les extensions rangent aussi leurs réglages ici.
        let stored = fs::read_dir(chromium.join("IndexedDB")).into_iter().flatten().flatten();
        gone.extend(
            stored.filter(|e| !e.file_name().to_string_lossy().starts_with("chrome-extension")).map(|e| e.path()),
        );
    }
    for path in gone {
        // Sous Windows, un processus de Chromium peut garder le fichier ouvert encore un instant.
        for _ in 0..10 {
            _ = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
            if !path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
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

/// Rend vrai au premier blocage depuis la dernière lecture de [`PENDING`] : il faut prévenir l'interface.
pub fn count(tab: u32, domain: &str) -> bool {
    BLOCKED.fetch_add(1, Relaxed);
    let mut pending = PENDING.lock().expect("blocages");
    let first = pending.is_empty();
    *pending.entry(tab).or_default().entry(domain.into()).or_default() += 1;
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackers_are_blocked_only_on_other_sites() {
        assert_eq!(
            tracker("https://stats.g.doubleclick.net/x", "https://journal.fr/").as_deref(),
            Some("doubleclick.net")
        );
        for (url, page) in [
            ("https://www.hotjar.com/app.js", "https://hotjar.com/"),
            ("https://notdoubleclick.net/", "https://journal.fr/"),
            ("https://hotjar.com/", ""),
        ] {
            assert_eq!(tracker(url, page), None, "{url}");
        }
        assert_eq!((site("https://www.a.fr:81/x"), site("http://b.a.fr")), ("a.fr", "b.a.fr"));
    }

    #[test]
    fn lists_keep_only_whole_domains() {
        let text = "! titre\n# note\n0.0.0.0 pub.exemple # x\n127.0.0.1 localhost\nMesure.exemple\n||regie.exemple^\n\
                    ||tiers.exemple^$third-party\n||a.exemple/pub.js\n@@||bien.exemple^\n||b.exemple^$script\n0.0.0.0 0.0.0.0\na.fr##.pub\n.x.fr";
        let mut list: Vec<String> = parse_list(text).into_iter().collect();
        list.sort();
        assert_eq!(list, ["mesure.exemple", "pub.exemple", "regie.exemple", "tiers.exemple"]);
        EXTRA.write().unwrap().extend(list);
        assert_eq!(tracker("https://x.regie.exemple/a", "https://journal.fr/").as_deref(), Some("regie.exemple"));
        assert_eq!(tracker("https://x.regie.exemple/a", "https://regie.exemple/"), None);
        assert_eq!(tracker("https://exemple/", "https://journal.fr/"), None);
    }

    #[test]
    fn wiping_takes_traces_and_leaves_the_rest() {
        let dir = std::env::temp_dir().join(format!("ferrox-efface-{}", std::process::id()));
        let chromium = dir.join("Chromium/Default");
        for sub in ["Network", "Local Storage", "IndexedDB/https_a.fr_0", "IndexedDB/chrome-extension_x"] {
            fs::create_dir_all(chromium.join(sub)).unwrap();
        }
        for name in ["historique.json", "favoris.json", "Chromium/Default/Preferences", "Chromium/Default/Cookies"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        let session = Session { closed: vec![Default::default()], ..Session::default() };
        fs::write(dir.join("session.json"), serde_json::to_vec(&session).unwrap()).unwrap();
        wipe(&dir, true, false);
        assert!(!dir.join("historique.json").exists() && chromium.join("Cookies").exists());
        let kept: Session = serde_json::from_slice(&fs::read(dir.join("session.json")).unwrap()).unwrap();
        assert!(kept.closed.is_empty());
        wipe(&dir, false, true);
        for gone in ["Cookies", "Network", "Local Storage", "IndexedDB/https_a.fr_0"] {
            assert!(!chromium.join(gone).exists(), "{gone}");
        }
        for left in ["favoris.json", "Chromium/Default/Preferences", "Chromium/Default/IndexedDB/chrome-extension_x"] {
            assert!(dir.join(left).exists(), "{left}");
        }
        fs::remove_dir_all(dir).unwrap();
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
