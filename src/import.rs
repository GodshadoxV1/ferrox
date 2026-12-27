//! Reprise des favoris et de l'historique d'un autre navigateur, sur demande seulement.
//!
//! Ni mots de passe ni cookies : ils sont chiffrés pour le navigateur d'origine, et Ferrox n'a pas de coffre.

use crate::store::{Link, Store, Visit, data_dir};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Found {
    pub bookmarks: Vec<Link>,
    pub history: HashMap<String, Visit>,
}

pub struct Source {
    pub id: String,
    pub name: String,
    dir: PathBuf,
}

/// Profils Chromium présents sur cet ordinateur : ils partagent tous le même format.
pub fn sources() -> Vec<Source> {
    let env = |key| std::env::var_os(key).map(PathBuf::from);
    let (base, folders) = if cfg!(target_os = "macos") {
        let base = env("HOME").map(|home| home.join("Library/Application Support"));
        (base, ["Google/Chrome", "BraveSoftware/Brave-Browser", "Microsoft Edge"])
    } else if cfg!(target_os = "windows") {
        let folders = ["Google/Chrome/User Data", "BraveSoftware/Brave-Browser/User Data", "Microsoft/Edge/User Data"];
        (env("LOCALAPPDATA"), folders)
    } else {
        (
            env("HOME").map(|home| home.join(".config")),
            ["google-chrome", "BraveSoftware/Brave-Browser", "microsoft-edge"],
        )
    };
    let Some(base) = base else { return Vec::new() };
    ["Chrome", "Brave", "Edge"].iter().zip(folders).flat_map(|(name, dir)| profiles(name, &base.join(dir))).collect()
}

fn json(path: &Path) -> Value {
    fs::read(path).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn profiles(browser: &str, root: &Path) -> Vec<Source> {
    let state = json(&root.join("Local State"));
    let known = state["profile"]["info_cache"].as_object();
    let mut list: Vec<(String, String)> =
        known.into_iter().flatten().map(|(id, p)| (id.clone(), text(p, "name"))).collect();
    if list.is_empty() {
        list.push(("Default".into(), String::new()));
    }
    list.sort();
    let several = list.len() > 1;
    list.into_iter()
        .filter(|(id, _)| Path::new(id).components().count() == 1 && !id.starts_with('.'))
        .map(|(id, name)| Source {
            id: format!("{browser}/{id}"),
            name: if several && !name.is_empty() { format!("{browser} — {name}") } else { browser.into() },
            dir: root.join(id),
        })
        .filter(|s| s.dir.join("Bookmarks").exists() || s.dir.join("History").exists())
        .collect()
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().into()
}

fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

pub fn read(source: &Source) -> Result<Found, String> {
    let mut found = Found::default();
    // Chrome range à part les favoris liés au compte Google.
    for file in ["Bookmarks", "AccountBookmarks"] {
        let roots = &json(&source.dir.join(file))["roots"];
        for (root, folder) in [("bookmark_bar", ""), ("other", "Autres favoris"), ("synced", "Favoris du téléphone")]
        {
            walk(&roots[root], folder, &mut found.bookmarks);
        }
    }
    let history = source.dir.join("History");
    if history.exists() {
        // Le navigateur verrouille sa base tant qu'il est ouvert : on lit une copie.
        let copy = data_dir().join("import.sqlite");
        let result = fs::create_dir_all(data_dir())
            .and_then(|()| fs::copy(&history, &copy))
            .map_err(|e| format!("Historique inaccessible : {e}"))
            .and_then(|_| visits(&copy).map_err(|e| format!("Historique illisible : {e}")));
        _ = fs::remove_file(&copy);
        found.history = result?;
    }
    Ok(found)
}

fn walk(node: &Value, folder: &str, out: &mut Vec<Link>) {
    for child in node["children"].as_array().into_iter().flatten() {
        let (name, url) = (text(child, "name"), text(child, "url"));
        if child["children"].is_array() {
            walk(child, &inside(folder, &name), out);
        } else if is_web(&url) {
            out.push(Link { url, title: name, folder: folder.into() });
        }
    }
}

fn inside(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.into() } else { format!("{folder} / {name}") }
}

/// Chrome compte en microsecondes depuis 1601.
const CHROME_EPOCH: i64 = 11_644_473_600;

fn visits(path: &Path) -> rusqlite::Result<HashMap<String, Visit>> {
    let base = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut query = base.prepare(
        "SELECT url, title, visit_count, last_visit_time FROM urls WHERE hidden = 0 AND last_visit_time > 0",
    )?;
    let rows = query.query_map([], |row| {
        let (count, last): (i64, i64) = (row.get(2)?, row.get(3)?);
        let last = (last / 1_000_000 - CHROME_EPOCH).max(0) as u64;
        let title = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        Ok((row.get::<_, String>(0)?, Visit { title, count: count.clamp(1, 1_000_000) as u32, last }))
    })?;
    rows.filter(|row| row.as_ref().map_or(true, |(url, _)| is_web(url))).collect()
}

/// Fichier choisi par l'utilisateur : favoris exportés (HTML, commun à tous les navigateurs)
/// ou historique de Google Takeout (JSON).
pub fn parse(content: &str) -> Result<Found, String> {
    let found = if content.trim_start().starts_with(['{', '[']) { takeout(content) } else { netscape(content) };
    if found.bookmarks.is_empty() && found.history.is_empty() {
        return Err("Rien à importer dans ce fichier. Il faut un export de favoris (.html) ou l’historique Chrome de Google Takeout (.json).".into());
    }
    Ok(found)
}

fn takeout(content: &str) -> Found {
    let mut found = Found::default();
    let root: Value = serde_json::from_str(content).unwrap_or_default();
    // Le nom de la liste dépend de la langue du compte : on reconnaît les entrées à leur forme.
    for entry in root.as_object().into_iter().flat_map(|o| o.values()).filter_map(Value::as_array).flatten() {
        let (url, Some(time)) = (text(entry, "url"), entry["time_usec"].as_u64()) else { continue };
        if is_web(&url) {
            let visit = found.history.entry(url).or_insert(Visit { title: String::new(), count: 0, last: 0 });
            visit.count += 1;
            if time / 1_000_000 >= visit.last {
                (visit.last, visit.title) = (time / 1_000_000, text(entry, "title"));
            }
        }
    }
    found
}

/// Format « Netscape » : une suite de <H3>dossier</H3><DL>…</DL> et de <A HREF="…">titre</A>.
fn netscape(content: &str) -> Found {
    let mut found = Found::default();
    let (mut path, mut next): (Vec<String>, String) = Default::default();
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('>') else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        let label = || unescape(after.split('<').next().unwrap_or_default().trim());
        let name = tag.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
        match name.as_str() {
            // La barre personnelle est la racine : ses favoris vont dans celle de Ferrox.
            "h3" if tag.to_ascii_lowercase().contains("personal_toolbar_folder") => next = String::new(),
            "h3" => next = label(),
            "dl" => path.push(std::mem::take(&mut next)),
            "/dl" => _ = path.pop(),
            "a" => {
                let at = tag.to_ascii_lowercase().find("href=\"").map(|at| at + 6);
                let url = at.and_then(|at| tag[at..].split('"').next()).map(unescape).unwrap_or_default();
                if is_web(&url) {
                    let folder = path.iter().filter(|p| !p.is_empty()).fold(String::new(), |f, name| inside(&f, name));
                    found.bookmarks.push(Link { url, title: label(), folder });
                }
            }
            _ => {}
        }
        rest = after;
    }
    found
}

fn unescape(text: &str) -> String {
    let pairs = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")];
    pairs.iter().fold(text.into(), |text: String, (from, to)| text.replace(from, to))
}

/// Ajoute sans doublon ; importer deux fois ne change rien. Rend le nombre de favoris et de pages ajoutés.
pub fn merge(store: &mut Store, found: Found) -> (usize, usize) {
    let before = (store.bookmarks.len(), store.history.len());
    for link in found.bookmarks {
        if !store.is_bookmarked(&link.url) {
            store.bookmarks.push(link);
        }
    }
    let mut added = 0;
    for (url, visit) in found.history {
        let known = store.history.entry(url).or_insert_with(|| {
            added += 1;
            Visit { title: String::new(), count: 0, last: 0 }
        });
        known.count = known.count.max(visit.count);
        known.last = known.last.max(visit.last);
        if known.title.is_empty() {
            known.title = visit.title;
        }
    }
    store.trim_history();
    (store.bookmarks.len() - before.0, added.min(store.history.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_profile_is_imported_once() {
        let root = std::env::temp_dir().join(format!("ferrox-chrome-{}", std::process::id()));
        fs::create_dir_all(root.join("Profile 1")).unwrap();
        fs::write(
            root.join("Local State"),
            r#"{"profile":{"info_cache":{"Profile 1":{"name":"Moi"},"../x":{"name":"Piège"}}}}"#,
        )
        .unwrap();
        fs::write(
            root.join("Profile 1/Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"children":[
            {"type":"url","name":"A","url":"https://a.fr/"},{"type":"url","name":"js","url":"javascript:alert(1)"},
            {"type":"folder","name":"Dev","children":[{"type":"url","name":"B","url":"https://b.fr/"}]}]}}}"#,
        )
        .unwrap();
        let base = Connection::open(root.join("Profile 1/History")).unwrap();
        base.execute_batch("CREATE TABLE urls(url TEXT, title TEXT, visit_count INT, last_visit_time INT, hidden INT);
            INSERT INTO urls VALUES('https://a.fr/','A',4,13350000000000000,0),('chrome://x','x',1,1,0),('https://c.fr/',NULL,1,13350000000000000,1);").unwrap();
        drop(base);
        let list = profiles("Chrome", &root);
        assert_eq!(list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["Chrome/Profile 1"]);
        let mut store = Store::load(Path::new("/inexistant"));
        assert_eq!(merge(&mut store, read(&list[0]).unwrap()), (2, 1));
        assert_eq!(merge(&mut store, read(&list[0]).unwrap()), (0, 0));
        assert_eq!((store.bookmarks[1].folder.as_str(), store.history["https://a.fr/"].count), ("Dev", 4));
        assert_eq!(store.history["https://a.fr/"].last, 13_350_000_000 - 11_644_473_600);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exported_files_are_understood() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1><H1>Bookmarks</H1><DL><p>
            <DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Barre de favoris</H3><DL><p><DT><A HREF="https://a.fr/?x=1&amp;y=2" ADD_DATE="1">Tom &amp; Léa</A>
            <DT><H3>Dev</H3><DL><p><DT><A HREF="https://b.fr/">B</A></DL><p></DL><p><DT><A HREF="javascript:x">J</A></DL>"#;
        let list = parse(html).unwrap().bookmarks;
        assert_eq!(
            (list.len(), list[0].url.as_str(), list[0].title.as_str()),
            (2, "https://a.fr/?x=1&y=2", "Tom & Léa")
        );
        assert_eq!((list[0].folder.as_str(), list[1].folder.as_str()), ("", "Dev"));
        let json = r#"{"Browser History":[{"url":"https://a.fr/","title":"vieux","time_usec":1000000},{"url":"https://a.fr/","title":"A","time_usec":9000000}]}"#;
        let visit = &parse(json).unwrap().history["https://a.fr/"];
        assert_eq!((visit.count, visit.last, visit.title.as_str()), (2, 9, "A"));
        assert!(parse("{}").is_err() && parse("").is_err() && parse("<a").is_err());
    }
}
