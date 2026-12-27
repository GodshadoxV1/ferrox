//! Extensions Chrome, chargées décompressées par Chromium au démarrage (`--load-extension`).
//! C'est Chromium qui les isole et applique leurs permissions ; Ferrox les installe, les montre et les coupe.

use crate::{archive, store::data_dir};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

const MAX_SIZE: u64 = 300 << 20;

pub struct Extension {
    /// Nom du dossier, et clé dans les réglages.
    pub dir: String,
    /// Identifiant donné par Chromium.
    pub id: String,
    pub name: String,
    pub version: String,
    pub about: String,
    pub wants: Vec<String>,
    /// Page du bouton de l'extension, et page de réglages.
    pub popup: String,
    pub options: String,
}

pub fn root() -> PathBuf {
    data_dir().join("extensions")
}

/// Dossiers à charger, séparés par des virgules comme l'attend Chromium.
pub fn enabled(list: &BTreeMap<String, bool>) -> String {
    let dirs = list.iter().filter(|(dir, on)| **on && is_plain(dir)).map(|(dir, _)| root().join(dir));
    let dirs = dirs.filter(|d| d.join("manifest.json").exists() && !d.to_string_lossy().contains(','));
    dirs.map(|d| d.to_string_lossy().into_owned()).collect::<Vec<_>>().join(",")
}

/// Chargée par Chromium depuis le démarrage. `loaded` : ce que [`enabled`] a rendu alors.
pub fn is_loaded(loaded: &str, dir: &str) -> bool {
    loaded.split(',').any(|path| Path::new(path).file_name().is_some_and(|name| name == dir))
}

impl Extension {
    pub fn url(&self, file: &str) -> String {
        format!("chrome-extension://{}/{file}", self.id)
    }
}

fn is_plain(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn list(known: &BTreeMap<String, bool>) -> Vec<(Extension, bool)> {
    known.iter().filter_map(|(dir, on)| Some((read(&root().join(dir), dir).ok()?, *on))).collect()
}

fn read(path: &Path, dir: &str) -> Result<Extension, String> {
    let text = fs::read_to_string(path.join("manifest.json"))
        .map_err(|_| "Ce dossier n’est pas une extension : manifest.json manque.")?;
    let manifest: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "Le fichier manifest.json est illisible.")?;
    if manifest["theme"].is_object() {
        return Err("C’est un thème Chrome, pas une extension. Ferrox a ses propres thèmes.".into());
    }
    match manifest["manifest_version"].as_u64() {
        Some(3) => {}
        Some(2) => {
            return Err(
                "Extension trop ancienne : Chromium n’accepte plus que la version 3 du format (Manifest V3).".into()
            );
        }
        _ => return Err("Le fichier manifest.json est incomplet.".into()),
    }
    let messages = messages(path, manifest["default_locale"].as_str());
    let text = |value: &Value| translate(value.as_str().unwrap_or_default(), &messages);
    let mut wants: Vec<String> = Vec::new();
    for key in ["permissions", "host_permissions", "optional_permissions", "optional_host_permissions"] {
        wants.extend(manifest[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(permission));
    }
    for script in manifest["content_scripts"].as_array().into_iter().flatten() {
        wants.extend(script["matches"].as_array().into_iter().flatten().filter_map(Value::as_str).map(permission));
    }
    wants.retain(|w| !w.is_empty());
    wants.sort();
    wants.dedup();
    let page = |value: &Value| value.as_str().unwrap_or_default().trim_start_matches('/').to_owned();
    let options = page(&manifest["options_ui"]["page"]);
    Ok(Extension {
        dir: dir.into(),
        id: identifier(path, manifest["key"].as_str()),
        name: text(&manifest["name"]),
        version: text(&manifest["version"]),
        about: text(&manifest["description"]),
        wants,
        popup: page(&manifest["action"]["default_popup"]),
        options: if options.is_empty() { page(&manifest["options_page"]) } else { options },
    })
}

/// Nom et version, si l'extension peut être chargée.
pub fn describe(path: &Path) -> Result<String, String> {
    read(path, "").map(|e| format!("{} {}", e.name, e.version))
}

/// Permission en clair. Celles qui n'exposent rien ne sont pas montrées.
fn permission(name: &str) -> String {
    match name {
        "<all_urls>" | "*://*/*" | "http://*/*" | "https://*/*" => "Lire et modifier tous les sites".into(),
        "tabs" | "webNavigation" => "Voir vos onglets et leurs adresses".into(),
        "history" => "Lire et modifier l’historique".into(),
        "bookmarks" => "Lire et modifier les favoris".into(),
        "cookies" => "Lire et modifier les cookies".into(),
        "webRequest" | "webRequestBlocking" => "Observer le trafic des sites".into(),
        "declarativeNetRequest" | "declarativeNetRequestWithHostAccess" => "Bloquer des requêtes".into(),
        "downloads" => "Gérer les téléchargements".into(),
        "nativeMessaging" => "Parler à des programmes de l’ordinateur".into(),
        "clipboardRead" => "Lire le presse-papiers".into(),
        "geolocation" => "Connaître votre position".into(),
        "management" => "Gérer les autres extensions".into(),
        "proxy" => "Rediriger tout le trafic".into(),
        "debugger" => "Contrôler entièrement les pages".into(),
        "scripting" | "userScripts" => "Exécuter du code dans les pages".into(),
        "storage" | "unlimitedStorage" | "alarms" | "contextMenus" | "activeTab" | "offscreen" | "sidePanel"
        | "notifications" | "idle" | "clipboardWrite" | "favicon" => String::new(),
        host if host.contains("://") => {
            format!("Lire et modifier {}", host.split("://").nth(1).unwrap_or(host).trim_end_matches("/*"))
        }
        other => other.into(),
    }
}

fn messages(path: &Path, locale: Option<&str>) -> Value {
    let read = |locale: &str| -> Option<Value> {
        let file = path.join("_locales").join(locale).join("messages.json");
        serde_json::from_slice(&fs::read(file).ok()?).ok()
    };
    // `locale` vient du manifeste : ne jamais le laisser sortir du dossier.
    let own = locale.filter(|l| l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    read(if crate::langue::english() { "en" } else { "fr" }).or_else(|| own.and_then(read)).unwrap_or_default()
}

/// Remplace un texte `__MSG_nom__` ; la casse du nom est libre.
fn translate(text: &str, messages: &Value) -> String {
    let Some(name) = text.strip_prefix("__MSG_").and_then(|t| t.strip_suffix("__")) else { return text.into() };
    let found = messages.as_object().and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)));
    found.and_then(|(_, m)| m["message"].as_str()).unwrap_or(name).into()
}

/// Identifiant calculé comme Chromium : empreinte de la clé publique, sinon du chemin.
fn identifier(path: &Path, key: Option<&str>) -> String {
    let source = key.and_then(base64).unwrap_or_else(|| {
        if cfg!(target_os = "windows") {
            let mut text = path.to_string_lossy().into_owned();
            if text.as_bytes().get(1) == Some(&b':') {
                text[..1].make_ascii_uppercase();
            }
            text.encode_utf16().flat_map(u16::to_le_bytes).collect()
        } else {
            path.to_string_lossy().into_owned().into_bytes()
        }
    });
    let sum = Sha256::digest(source);
    sum[..16].iter().flat_map(|b| [b >> 4, b & 15]).map(|n| char::from(b'a' + n)).collect()
}

pub fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut count) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// Installe une archive (.zip, .crx) ou un dossier. Rend le nom du dossier créé, et l'extension.
pub fn install(from: &Path) -> Result<Extension, String> {
    // Une installation à la fois : elles partagent le dossier de travail.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let disk = |e: io::Error| format!("Installation impossible : {e}");
    fs::create_dir_all(root()).map_err(disk)?;
    let temp = root().join("en-cours");
    _ = fs::remove_dir_all(&temp);
    let result = if from.is_dir() {
        let mut left = MAX_SIZE;
        copy(from, &temp, &mut left).map_err(disk)
    } else {
        archive::extract_extension(from, &temp, MAX_SIZE)
    };
    let done = result.and_then(|()| {
        // Beaucoup d'archives contiennent un dossier unique, qui contient l'extension.
        let inner =
            fs::read_dir(&temp).map_err(disk)?.flatten().map(|e| e.path()).find(|p| p.join("manifest.json").exists());
        let source = if temp.join("manifest.json").exists() { temp.clone() } else { inner.unwrap_or(temp.clone()) };
        let found = read(&source, "")?;
        // Dossier réservé à Chrome, avec lequel Chromium refuse de charger l'extension.
        _ = fs::remove_dir_all(source.join("_metadata"));
        let slug: String =
            found.name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let slug = slug.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
        let dir = if slug.is_empty() { "extension".into() } else { slug };
        let target = root().join(&dir);
        if target.exists() {
            fs::remove_dir_all(&target).map_err(disk)?; // même extension, autre version
        }
        fs::rename(&source, &target).map_err(disk)?;
        read(&target, &dir)
    });
    _ = fs::remove_dir_all(&temp);
    done
}

fn copy(from: &Path, to: &Path, left: &mut u64) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            if entry.file_name() != "node_modules" && entry.file_name() != ".git" {
                copy(&entry.path(), &target, left)?;
            }
        } else if kind.is_file() {
            // Les liens symboliques sont ignorés : ils pourraient mener hors du dossier choisi.
            let size = entry.metadata()?.len();
            *left = left.checked_sub(size).ok_or_else(|| io::Error::other("dossier trop volumineux"))?;
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

pub fn remove(dir: &str) -> Result<(), String> {
    if !is_plain(dir) {
        return Err("Extension inconnue.".into());
    }
    fs::remove_dir_all(root().join(dir)).map_err(|e| format!("Suppression impossible : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_match_chromium() {
        // Clé publique et identifiant publiés dans la documentation de Chromium (extension de test).
        assert_eq!(base64("SGVsbG8=").unwrap(), b"Hello");
        assert_eq!(base64("+/+/ AZaz09").unwrap(), [0xfb, 0xff, 0xbf, 0x01, 0x96, 0xb3, 0xd3]);
        assert_eq!(base64("a*b="), None);
        let id = identifier(Path::new("/a/b"), None);
        assert!(id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b)));
        assert_ne!(id, identifier(Path::new("/a/c"), None));
    }

    #[test]
    fn manifests_are_described_and_old_ones_refused() {
        let dir = std::env::temp_dir().join(format!("ferrox-ext-{}", std::process::id()));
        fs::create_dir_all(dir.join("_locales/fr")).unwrap();
        fs::write(dir.join("_locales/fr/messages.json"), r#"{"Nom":{"message":"Bloqueur"}}"#).unwrap();
        let write = |text: &str| fs::write(dir.join("manifest.json"), text).unwrap();
        write(
            r#"{"manifest_version":3,"name":"__MSG_nom__","version":"1.2","permissions":["tabs","storage"],
            "host_permissions":["<all_urls>"],"action":{"default_popup":"p.html"}}"#,
        );
        let found = read(&dir, "x").unwrap();
        assert_eq!((found.name.as_str(), found.version.as_str(), found.popup.as_str()), ("Bloqueur", "1.2", "p.html"));
        assert_eq!(found.wants, ["Lire et modifier tous les sites", "Voir vos onglets et leurs adresses"]);
        write(r#"{"manifest_version":2,"name":"x"}"#);
        assert!(read(&dir, "x").err().unwrap().contains("Manifest V3"));
        assert!(!is_plain("../x") && !is_plain("") && is_plain("ublock-2"));
        assert!(is_loaded("/a/ad-x,/a/b", "b") && !is_loaded("/a/ad-x,/a/b", "x") && !is_loaded("", "x"));
        fs::remove_dir_all(dir).unwrap();
    }
}
