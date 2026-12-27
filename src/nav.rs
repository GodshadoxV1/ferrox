//! Barre d'adresse : distinguer adresse et recherche, proposer des suggestions.

use crate::store::{Config, Store, now};

pub const ENGINES: [(&str, &str, &str); 7] = [
    ("google", "Google", "https://www.google.com/search?q=%s"),
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
    ("bing", "Bing", "https://www.bing.com/search?q=%s"),
    ("brave", "Brave Search", "https://search.brave.com/search?q=%s"),
    ("qwant", "Qwant", "https://www.qwant.com/?q=%s"),
    ("ecosia", "Ecosia", "https://www.ecosia.org/search?q=%s"),
    ("startpage", "Startpage", "https://www.startpage.com/sp/search?query=%s"),
];

pub fn engine(config: &Config) -> (&str, &str) {
    let custom = &config.custom_engine;
    if config.engine == "perso" && custom.starts_with("https://") && custom.contains("%s") {
        return ("Moteur personnalisé", custom);
    }
    let (_, name, url) = ENGINES.iter().find(|e| e.0 == config.engine).unwrap_or(&ENGINES[0]);
    (name, url)
}

pub fn search(config: &Config, text: &str) -> String {
    engine(config).1.replace("%s", &encode(text))
}

pub fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
        out
    })
}

/// Transforme la saisie en adresse, ou renvoie `None` si c'est une recherche.
pub fn as_url(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() || input.contains(char::is_whitespace) {
        return None;
    }
    const SCHEMES: [&str; 8] =
        ["http://", "https://", "file://", "ferrox://", "about:", "data:", "view-source:", "blob:"];
    let lower = input.to_ascii_lowercase();
    if SCHEMES.iter().any(|s| lower.starts_with(s)) {
        return Some(input.into());
    }
    let authority = input.split(['/', '?', '#']).next()?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => (host, true),
        Some(_) if !authority.starts_with('[') => return None,
        _ => (authority, false),
    };
    let ip = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().ok();
    if ip.is_some() || host.eq_ignore_ascii_case("localhost") {
        return Some(format!("http://{input}"));
    }
    let labels: Vec<&str> = host.split('.').collect();
    let valid = labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'));
    let tld = labels.last().is_some_and(|l| l.chars().count() >= 2 && l.chars().any(char::is_alphabetic));
    // « main.rs » ou « 3.14 » : sans barre oblique, un vrai domaine se tape tel quel ; l'ambiguïté va au domaine.
    if valid && ((labels.len() > 1 && tld) || (labels.len() == 1 && port)) {
        let scheme = if labels.len() == 1 { "http" } else { "https" };
        return Some(format!("{scheme}://{input}"));
    }
    None
}

pub fn resolve(config: &Config, input: &str) -> String {
    as_url(input).unwrap_or_else(|| search(config, input.trim()))
}

/// Partie lisible d'une adresse, sans protocole ni « www. ».
pub fn short(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.strip_prefix("www.").unwrap_or(rest).trim_end_matches('/')
}

pub fn host(url: &str) -> &str {
    short(url).split(['/', '?', '#']).next().unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub kind: &'static str,
    pub title: String,
    pub url: String,
}

const ROWS: usize = 8;

pub fn suggest(store: &Store, input: &str) -> Vec<Suggestion> {
    let typed = input.trim();
    if typed.is_empty() {
        return Vec::new();
    }
    let search = Suggestion {
        kind: "search",
        title: format!("{typed} — {}", engine(&store.config).0),
        url: search(&store.config, typed),
    };
    let first = match as_url(typed) {
        Some(url) => vec![Suggestion { kind: "url", title: typed.into(), url }, search],
        None => vec![search],
    };

    let needle = typed.to_lowercase();
    let words: Vec<&str> = needle.split_whitespace().collect();
    let rank = |url: &str, title: &str| -> Option<f64> {
        let (link, title) = (short(url).to_lowercase(), title.to_lowercase());
        let hit = words.iter().all(|w| link.contains(w) || title.contains(w));
        hit.then(|| {
            if link.starts_with(&needle) {
                8.0
            } else if host(&link).contains(&needle) {
                4.0
            } else {
                1.0
            }
        })
    };
    let now = now();
    let marks = store
        .bookmarks
        .iter()
        .filter_map(|b| rank(&b.url, &b.title).map(|s| (s * 3.0, "star", b.url.as_str(), b.title.as_str())));
    let visits = store.history.iter().filter_map(|(url, v)| {
        let days = now.saturating_sub(v.last) as f64 / 86_400.0;
        let weight = (1.0 + f64::from(v.count)).ln() / (1.0 + days / 14.0);
        rank(url, &v.title).map(|s| (s * weight, "history", url.as_str(), v.title.as_str()))
    });
    let mut hits: Vec<_> = marks.chain(visits).collect();
    hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.2.cmp(b.2)));

    let mut out = first;
    for (_, kind, url, title) in hits {
        if out.len() == ROWS {
            break;
        }
        if out.iter().all(|s| s.url != url) {
            let title = if title.is_empty() { short(url) } else { title };
            out.push(Suggestion { kind, title: title.into(), url: url.into() });
        }
    }
    out
}

/// Adresse des suggestions de Google, ou rien si la saisie ne doit pas quitter l'ordinateur.
pub fn suggest_url(config: &Config, input: &str) -> Option<String> {
    let typed = input.trim();
    let wanted = config.web_suggest && engine(config).0 == "Google";
    (wanted && !typed.is_empty() && typed.len() <= 200 && !typed.contains("://") && as_url(typed).is_none())
        .then(|| format!("https://www.google.com/complete/search?client=chrome&hl=fr&q={}", encode(typed)))
}

/// Réponse de Google : `["saisie", ["proposition", …], …]`.
pub fn parse_suggest(body: &[u8]) -> Vec<String> {
    let answer: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let list = answer[1].as_array().into_iter().flatten().filter_map(|v| v.as_str());
    list.filter(|text| !text.contains("://")).map(Into::into).collect()
}

/// Complète la liste locale : trois pages déjà vues au plus, puis Google.
pub fn add_web(config: &Config, items: &mut Vec<Suggestion>, typed: &str, web: Vec<String>) {
    let head = items.iter().take_while(|s| ["url", "search"].contains(&s.kind)).count();
    if !web.is_empty() {
        items.truncate(head + 3);
    }
    let typed = typed.trim().to_lowercase();
    for text in web.into_iter().filter(|t| t.to_lowercase() != typed).take(ROWS - items.len()) {
        items.push(Suggestion { kind: "web", url: search(config, &text), title: text });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn address_or_search() {
        for (input, expected) in [
            ("exemple.fr", "https://exemple.fr"),
            (" exemple.fr/a?b=c ", "https://exemple.fr/a?b=c"),
            ("https://a.fr", "https://a.fr"),
            ("localhost:3000/x", "http://localhost:3000/x"),
            ("192.168.1.1", "http://192.168.1.1"),
            ("[::1]:80", "http://[::1]:80"),
            ("nas:8080", "http://nas:8080"),
            ("éléphant.fr", "https://éléphant.fr"),
            ("ferrox://settings", "ferrox://settings"),
        ] {
            assert_eq!(as_url(input).as_deref(), Some(expected), "{input}");
        }
        for input in ["", "rust", "exemple.fr avis", "3.14", "c++", "javascript:alert(1)", "a..b", "define:mot", "fin."]
        {
            assert_eq!(as_url(input), None, "{input}");
        }
    }

    #[test]
    fn search_is_encoded() {
        let mut config = Config::default();
        assert_eq!(resolve(&config, "c++ & été"), "https://www.google.com/search?q=c%2B%2B%20%26%20%C3%A9t%C3%A9");
        config.engine = "perso".into();
        config.custom_engine = "javascript:%s".into();
        assert!(resolve(&config, "x").starts_with("https://www.google.com/"));
        config.custom_engine = "https://moi.fr/?s=%s".into();
        assert_eq!(resolve(&config, "x"), "https://moi.fr/?s=x");
    }

    #[test]
    fn google_completes_searches_only() {
        let mut config = Config::default();
        assert!(suggest_url(&config, " météo p").is_some_and(|u| u.ends_with("&q=m%C3%A9t%C3%A9o%20p")));
        for kept_here in ["", "exemple.fr/secret", "https://a.fr/?jeton=x y"] {
            assert_eq!(suggest_url(&config, kept_here), None, "{kept_here}");
        }
        let web = parse_suggest(r#"["mé",["Mé","météo","http://a.fr","mémoire"],[],{}]"#.as_bytes());
        let page = |url: &str| Suggestion { kind: "history", title: String::new(), url: url.into() };
        let mut items = vec![Suggestion { kind: "search", title: String::new(), url: String::new() }];
        items.extend(["a", "b", "c", "d"].map(page));
        add_web(&config, &mut items, "mé ", web);
        assert_eq!(
            items.iter().map(|s| s.kind).collect::<Vec<_>>(),
            ["search", "history", "history", "history", "web", "web"]
        );
        assert_eq!(items[4].url, "https://www.google.com/search?q=m%C3%A9t%C3%A9o");
        assert!(parse_suggest(b"<html>").is_empty() && parse_suggest(b"[1]").is_empty());
        config.web_suggest = false;
        assert_eq!(suggest_url(&config, "météo"), None);
    }

    #[test]
    fn suggestions_rank_and_deduplicate() {
        let mut store = Store::load(Path::new("/inexistant"));
        for _ in 0..5 {
            store.visit("https://github.com/");
        }
        store.visit("https://blog.fr/github-astuces");
        store.toggle_bookmark("https://github.com/", "GitHub");
        let list = suggest(&store, "github");
        assert_eq!(list[0].kind, "search");
        assert_eq!((list[1].kind, list[1].url.as_str()), ("star", "https://github.com/"));
        assert_eq!(list.len(), 3);
        assert_eq!(suggest(&store, "github.com")[0].kind, "url");
        assert!(suggest(&store, "  ").is_empty());
    }
}
