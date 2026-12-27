//! Reprise des données d'un autre navigateur, sur demande seulement et après aperçu.
//!
//! Depuis un profil, ni mots de passe ni cookies : ils y sont chiffrés pour le navigateur d'origine. Les mots de
//! passe passent par le fichier CSV que ce navigateur sait exporter.

use crate::{
    archive, ext, nav,
    store::{Engine, Link, Store, Visit, data_dir},
    vault::{self, Login, Vault},
};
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
    pub engines: Vec<Engine>,
    pub logins: Vec<Login>,
    /// Extensions du profil : nom et dossier décompressé.
    pub extensions: Vec<(String, PathBuf)>,
    /// Ce qui a été vu mais ne sera pas repris, et pourquoi.
    pub notes: Vec<String>,
}

/// Catégories, dans l'ordre de l'aperçu.
pub const PARTS: [(&str, &str); 5] = [
    ("favoris", "Favoris"),
    ("historique", "Pages d’historique"),
    ("moteurs", "Moteurs de recherche"),
    ("mots", "Mots de passe"),
    ("extensions", "Extensions"),
];

/// Import lu, en attente de l'accord de l'utilisateur.
pub struct Preview {
    pub from: String,
    pub found: Found,
    /// Catégories choisies.
    pub picked: Vec<&'static str>,
}

impl Preview {
    pub fn new(from: String, found: Found) -> Self {
        let mut preview = Self { from, found, picked: Vec::new() };
        // Une extension peut tout lire : elle n'est jamais cochée d'avance.
        let picked = PARTS.iter().map(|p| p.0).filter(|p| preview.found.count(p) > 0 && *p != "extensions");
        preview.picked = picked.collect();
        preview
    }
}

impl Found {
    pub fn count(&self, part: &str) -> usize {
        match part {
            "favoris" => self.bookmarks.len(),
            "historique" => self.history.len(),
            "moteurs" => self.engines.len(),
            "mots" => self.logins.len(),
            _ => self.extensions.len(),
        }
    }

    /// Déjà présents dans Ferrox. Rien pour les mots de passe : le savoir demanderait d'ouvrir le coffre.
    pub fn known(&self, part: &str, store: &Store) -> usize {
        match part {
            "favoris" => self.bookmarks.iter().filter(|b| store.is_bookmarked(&b.url)).count(),
            "historique" => self.history.keys().filter(|url| store.history.contains_key(*url)).count(),
            "moteurs" => self.engines.iter().filter(|e| store.config.engines.iter().any(|o| o.url == e.url)).count(),
            _ => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        PARTS.iter().all(|p| self.count(p.0) == 0)
    }

    pub fn add(&mut self, other: Found) {
        self.bookmarks.extend(other.bookmarks);
        self.history.extend(other.history);
        self.engines.extend(other.engines);
        self.logins.extend(other.logins);
        self.notes.extend(other.notes);
    }
}

#[derive(Clone, PartialEq)]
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
    let mut all: Vec<Source> = ["Chrome", "Brave", "Edge"]
        .iter()
        .zip(folders)
        .flat_map(|(name, dir)| profiles(name, &base.join(dir)))
        .collect();
    let roots = if cfg!(target_os = "macos") {
        vec![base.join("Firefox/Profiles")]
    } else if cfg!(target_os = "windows") {
        env("APPDATA").map(|dir| dir.join("Mozilla/Firefox/Profiles")).into_iter().collect()
    } else {
        let home = env("HOME").unwrap_or_default();
        [".mozilla/firefox", ".config/mozilla/firefox", "snap/firefox/common/.mozilla/firefox"]
            .map(|d| home.join(d))
            .into()
    };
    all.extend(roots.iter().flat_map(|root| firefox(root)));
    all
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

/// Dossiers de profil de Firefox : « k3x9.default-release ». Un dossier sans base de favoris n'a jamais servi.
fn firefox(root: &Path) -> Vec<Source> {
    let mut list: Vec<Source> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join(PLACES).exists())
        .map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let name = id.split_once('.').map_or(id.as_str(), |p| p.1);
            Source { id: format!("Firefox/{id}"), name: format!("Firefox — {name}"), dir: e.path() }
        })
        .collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    if let [one] = list.as_mut_slice() {
        one.name = "Firefox".into();
    }
    list
}

const PLACES: &str = "places.sqlite";

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().into()
}

fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Favoris et historique de Firefox, dans la même base.
fn read_places(dir: &Path) -> Result<Found, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Base de Firefox illisible : {e}");
    let copy = data_dir().join("import-places.sqlite");
    let wal = |path: &Path| path.with_extension("sqlite-wal");
    let result = (|| {
        fs::create_dir_all(data_dir()).and_then(|()| fs::copy(dir.join(PLACES), &copy)).map_err(|e| fail(&e))?;
        // Firefox ouvert garde ses dernières écritures dans ce second fichier.
        if wal(&dir.join(PLACES)).exists() {
            fs::copy(wal(&dir.join(PLACES)), wal(&copy)).map_err(|e| fail(&e))?;
        }
        places(&copy).map_err(|e| fail(&e))
    })();
    for file in [copy.clone(), wal(&copy), copy.with_extension("sqlite-shm")] {
        _ = fs::remove_file(file);
    }
    let mut found = result?;
    found.notes.push("Mots de passe : dans Firefox, « Mots de passe », puis « Exporter ». Importez ensuite ce fichier CSV. Les extensions de Firefox ne fonctionnent pas sur Chromium.".into());
    Ok(found)
}

fn places(path: &Path) -> rusqlite::Result<Found> {
    let base = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut found = Found::default();
    let mut query = base.prepare(
        "SELECT url, title, visit_count, last_visit_date FROM moz_places WHERE hidden = 0 AND last_visit_date > 0",
    )?;
    let rows = query.query_map([], |row| {
        let title = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        let (count, last): (i64, i64) = (row.get(2)?, row.get(3)?);
        let visit = Visit { title, count: count.clamp(1, 1_000_000) as u32, last: (last / 1_000_000).max(0) as u64 };
        Ok((row.get::<_, String>(0)?, visit))
    })?;
    found.history = rows.filter(|row| row.as_ref().map_or(true, |(url, _)| is_web(url))).collect::<Result<_, _>>()?;

    // Dossiers (type 2) puis favoris (type 1). Les étiquettes y sont aussi rangées : leur racine est laissée de côté.
    let mut query = base.prepare("SELECT id, parent, title, guid FROM moz_bookmarks WHERE type = 2")?;
    let rows = query.query_map([], |row| {
        let title = row.get::<_, Option<String>>(2)?.unwrap_or_default();
        Ok((
            row.get::<_, i64>(0)?,
            (row.get::<_, i64>(1)?, title, row.get::<_, Option<String>>(3)?.unwrap_or_default()),
        ))
    })?;
    let folders: HashMap<i64, (i64, String, String)> = rows.collect::<Result<_, _>>()?;
    let folder = |mut id: i64| -> Option<String> {
        let mut names = Vec::new();
        for _ in 0..64 {
            let (parent, title, guid) = folders.get(&id)?;
            match guid.as_str() {
                "tags________" => return None,
                "toolbar_____" | "root________" => break,
                "menu________" | "unfiled_____" => {
                    names.push("Autres favoris");
                    break;
                }
                "mobile______" => {
                    names.push("Favoris du téléphone");
                    break;
                }
                _ => names.push(title),
            }
            id = *parent;
        }
        Some(names.iter().rev().fold(String::new(), |path, name| inside(&path, name)))
    };
    let mut query = base.prepare(
        "SELECT p.url, b.title, b.parent FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk WHERE b.type = 1 ORDER BY b.parent, b.position",
    )?;
    let rows = query.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?.unwrap_or_default(), row.get::<_, i64>(2)?))
    })?;
    for row in rows {
        let (url, title, parent) = row?;
        if let Some(folder) = folder(parent).filter(|_| is_web(&url)) {
            found.bookmarks.push(Link { url, title, folder });
        }
    }
    Ok(found)
}

pub fn read(source: &Source) -> Result<Found, String> {
    if source.dir.join(PLACES).exists() {
        return read_places(&source.dir);
    }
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
        match result {
            Ok(history) => found.history = history,
            Err(error) => found.notes.push(error),
        }
    }
    let web = source.dir.join("Web Data");
    if web.exists() {
        let copy = data_dir().join("import-web.sqlite");
        if fs::copy(&web, &copy).is_ok() {
            found.engines = engines(&copy).unwrap_or_default();
        }
        _ = fs::remove_file(&copy);
    }
    found.extensions = extensions(&source.dir.join("Extensions"));
    found.notes.push("Mots de passe et connexions aux sites : chiffrés pour l’autre navigateur. Exportez ses mots de passe en CSV, puis importez ce fichier.".into());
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

/// Moteur au format de Chrome (`{searchTerms}`), ramené à celui de Ferrox (`%s`).
fn engine(name: &str, key: &str, url: &str) -> Option<Engine> {
    let mut url = url.replace("{searchTerms}", "%s").replace("{google:baseURL}", "https://www.google.com/");
    // Les autres paramètres entre accolades sont facultatifs.
    while let Some(start) = url.find('{') {
        let end = url[start..].find('}')? + start;
        url.replace_range(start..=end, "");
    }
    let key = key.split('.').next().unwrap_or_default();
    let id = format!("i-{}", nav::host(&url));
    nav::valid_engine(&url).then(|| Engine { id, name: name.into(), key: key.into(), url })
}

fn engines(path: &Path) -> rusqlite::Result<Vec<Engine>> {
    let base = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut query = base.prepare("SELECT short_name, keyword, url FROM keywords")?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    let rows: Vec<(String, String, String)> = rows.collect::<Result<_, _>>()?;
    Ok(rows.iter().filter_map(|(name, key, url)| engine(name, key, url)).take(100).collect())
}

/// Extensions d'un profil : `Extensions/<identifiant>/<version>/manifest.json`.
fn extensions(root: &Path) -> Vec<(String, PathBuf)> {
    let folders = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let latest = folders(root)
        .into_iter()
        .filter_map(|dir| folders(&dir).into_iter().filter(|v| v.join("manifest.json").exists()).max());
    let mut list: Vec<_> = latest.filter_map(|dir| Some((ext::describe(&dir).ok()?, dir))).collect();
    list.sort();
    list
}

/// Fichier choisi par l'utilisateur : favoris exportés (HTML, commun à tous les navigateurs)
/// historique ou moteurs de Google Takeout (JSON), mots de passe (CSV).
pub fn parse(content: &str) -> Result<Found, String> {
    let found = if content.trim_start().starts_with(['{', '[']) {
        takeout(content)
    } else if let Some((logins, skipped)) = vault::parse_csv(content) {
        let note = format!("{skipped} lignes ignorées : applications, notes ou entrées sans mot de passe.");
        Found { logins, notes: if skipped > 0 { vec![note] } else { Vec::new() }, ..Found::default() }
    } else {
        netscape(content)
    };
    if found.is_empty() {
        return Err("Rien à importer dans ce fichier. Il faut des favoris (.html), des mots de passe (.csv), ou une archive de Google Takeout (.zip, .json).".into());
    }
    Ok(found)
}

fn takeout(content: &str) -> Found {
    let mut found = Found::default();
    let root: Value = serde_json::from_str(content).unwrap_or_default();
    for entry in root.as_object().into_iter().flat_map(|o| o.values()).filter_map(Value::as_array).flatten() {
        found.engines.extend(engine(&text(entry, "short_name"), &text(entry, "keyword"), &text(entry, "url")));
    }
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

/// Archive (.zip) ou fichier simple, d'après son contenu.
pub fn open(path: &Path, say: &dyn Fn(String)) -> Result<Found, String> {
    let head = fs::File::open(path).and_then(|mut f| {
        let mut head = [0; 2];
        std::io::Read::read_exact(&mut f, &mut head).map(|()| head)
    });
    if head.map_err(|e| format!("Fichier illisible : {e}"))? == *b"PK" {
        return archive::read_takeout(path, say);
    }
    if fs::metadata(path).map_or(0, |m| m.len()) > archive::MAX_FILE {
        return Err("Fichier trop lourd.".into());
    }
    let content = fs::read(path).map_err(|e| format!("Fichier illisible : {e}"))?;
    parse(&String::from_utf8_lossy(&content))
}

/// Ajoute sans doublon ; importer deux fois ne change rien. Rend le nombre de favoris et de pages ajoutés.
fn merge(store: &mut Store, found: Found) -> (usize, usize) {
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

/// Range les catégories choisies et rend le compte rendu, une ligne par catégorie.
pub fn apply(store: &mut Store, preview: Preview) -> Vec<String> {
    let Preview { mut found, picked, .. } = preview;
    let mut report = Vec::new();
    let has = |part: &str| picked.contains(&part);
    if !has("favoris") {
        found.bookmarks.clear();
    }
    if !has("historique") {
        found.history.clear();
    }
    let (engines, logins, extensions) =
        (std::mem::take(&mut found.engines), std::mem::take(&mut found.logins), std::mem::take(&mut found.extensions));
    let (wanted_marks, wanted_pages) = (found.bookmarks.len(), found.history.len());
    let (marks, pages) = merge(store, found);
    if has("favoris") {
        report.push(format!("Favoris : {marks} ajoutés, {} déjà présents.", wanted_marks - marks));
    }
    if has("historique") {
        report.push(format!(
            "Historique : {pages} pages ajoutées, {} déjà présentes ou trop anciennes.",
            wanted_pages.saturating_sub(pages)
        ));
    }
    if has("moteurs") {
        let before = store.config.engines.len();
        for mut engine in engines {
            let list = &mut store.config.engines;
            if !list.iter().any(|e| e.url == engine.url || e.id == engine.id) {
                if list.iter().any(|e| e.key.eq_ignore_ascii_case(&engine.key)) {
                    engine.key.clear();
                }
                list.push(engine);
            }
        }
        report.push(format!("Moteurs de recherche : {} ajoutés.", store.config.engines.len() - before));
    }
    if has("mots") {
        report.push(match Vault::open().and_then(|mut vault| {
            let total = logins.len();
            let added = logins.into_iter().filter(|l| vault.add(l.clone())).count();
            vault.save().map(|()| (added, total - added))
        }) {
            Ok((added, updated)) => format!("Mots de passe : {added} ajoutés, {updated} mis à jour. Supprimez maintenant le fichier CSV : il est en clair."),
            Err(error) => format!("Mots de passe : rien n’a été repris. {error}"),
        });
    }
    if has("extensions") {
        for (name, path) in extensions {
            report.push(match ext::install(&path) {
                Ok(done) => {
                    store.config.extensions.insert(done.dir, true);
                    format!("Extension {name} : installée, active au prochain démarrage.")
                }
                Err(error) => format!("Extension {name} : {error}"),
            });
        }
    }
    report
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
    fn firefox_profile_is_read_without_tags() {
        let root = std::env::temp_dir().join(format!("ferrox-firefox-{}", std::process::id()));
        fs::create_dir_all(root.join("k3x.default-release")).unwrap();
        fs::create_dir_all(root.join("vide.default")).unwrap();
        let base = Connection::open(root.join("k3x.default-release/places.sqlite")).unwrap();
        base.execute_batch("PRAGMA journal_mode=WAL;
            CREATE TABLE moz_places(id INT, url TEXT, title TEXT, visit_count INT, last_visit_date INT, hidden INT);
            CREATE TABLE moz_bookmarks(id INT, type INT, fk INT, parent INT, position INT, title TEXT, guid TEXT);
            INSERT INTO moz_places VALUES(1,'https://a.fr/','A',3,1700000000000000,0),(2,'https://b.fr/','B',0,NULL,0),(3,'place:x','x',1,1,0);
            INSERT INTO moz_bookmarks VALUES(1,2,NULL,0,0,'','root________'),(2,2,NULL,1,0,'menu','menu________'),(3,2,NULL,1,1,'toolbar','toolbar_____'),
              (4,2,NULL,1,2,'tags','tags________'),(5,2,NULL,3,0,'Dev','abc'),(6,2,NULL,4,0,'etiquette','def'),
              (10,1,1,3,0,'A barre','x1'),(11,1,2,5,0,'B dev','x2'),(12,1,1,6,0,NULL,'x3'),(13,1,3,2,0,'place','x4'),(14,1,2,2,1,'B menu','x5');").unwrap();
        // Base laissée ouverte, comme quand Firefox tourne : tout est encore dans le journal.
        let list = firefox(&root);
        assert_eq!(list.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Firefox"]);
        let found = read(&list[0]).unwrap();
        let marks: Vec<(&str, &str)> = found.bookmarks.iter().map(|b| (b.title.as_str(), b.folder.as_str())).collect();
        assert_eq!(marks, [("B menu", "Autres favoris"), ("A barre", ""), ("B dev", "Dev")]);
        assert_eq!(found.history.len(), 1);
        assert_eq!((found.history["https://a.fr/"].count, found.history["https://a.fr/"].last), (3, 1_700_000_000));
        drop(base);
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
