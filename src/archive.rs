//! Archives ZIP : Google Takeout, sauvegardes de Ferrox, extensions.

use crate::{
    film,
    import::{self, Found},
    store::{Config, Link, Visit, data_dir, write_bytes},
};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Taille décompressée acceptée pour un fichier : un ZIP piégé peut se gonfler sans limite.
pub const MAX_FILE: u64 = 512 << 20;
const MAX_WALL: u64 = 1_000_000_000;

fn open(path: &Path) -> Result<ZipArchive<File>, String> {
    let file = File::open(path).map_err(|e| format!("Archive inaccessible : {e}"))?;
    ZipArchive::new(file).map_err(|_| "Archive ZIP illisible ou incomplète.".into())
}

fn read_entry(zip: &mut ZipArchive<File>, name: &str, max: u64) -> Result<Vec<u8>, String> {
    let entry = zip.by_name(name).map_err(|_| format!("{name} : illisible dans l’archive."))?;
    let mut data = Vec::new();
    entry.take(max + 1).read_to_end(&mut data).map_err(|e| format!("{name} : {e}"))?;
    if data.len() as u64 > max { Err(format!("{name} : trop volumineux.")) } else { Ok(data) }
}

/// Archive de Google Takeout. Les noms de fichiers changent avec la langue du compte : seul leur contenu compte.
pub fn read_takeout(path: &Path, say: &dyn Fn(String)) -> Result<Found, String> {
    let mut zip = open(path)?;
    let useful = |name: &str| {
        let low = name.to_lowercase();
        let kind = [".html", ".json", ".csv"].iter().any(|e| low.ends_with(e));
        // Le reste de Takeout (photos, courrier…) compte des milliers de fichiers JSON sans rapport.
        kind && (low.contains("chrome")
            || low.contains("password")
            || low.contains("passe")
            || low.split('/').count() <= 2)
    };
    let names: Vec<String> = zip.file_names().flatten().filter(|n| useful(n)).take(200).map(Into::into).collect();
    let mut all = Found::default();
    for (n, name) in names.iter().enumerate() {
        say(format!("Lecture de l’archive : {} sur {}", n + 1, names.len()));
        let short = name.rsplit('/').next().unwrap_or(name);
        match read_entry(&mut zip, name, MAX_FILE) {
            Ok(data) => match import::parse(&String::from_utf8_lossy(&data)) {
                Ok(found) => all.add(found),
                Err(_) => all.notes.push(format!("{short} : rien que Ferrox puisse reprendre.")),
            },
            Err(error) => all.notes.push(error),
        }
    }
    if all.is_empty() {
        return Err("Cette archive ne contient pas de données Chrome. Dans Google Takeout, cochez « Chrome ».".into());
    }
    Ok(all)
}

/// Décompresse une extension (.zip, ou .crx : un ZIP précédé d'un en-tête que `zip` sait sauter).
pub fn extract_extension(from: &Path, to: &Path, max: u64) -> Result<(), String> {
    let mut zip = open(from)?;
    let mut left = max;
    for n in 0..zip.len() {
        let mut entry = zip.by_index(n).map_err(|_| "Archive endommagée.")?;
        // `enclosed_name` refuse les chemins absolus et ceux qui remontent.
        let Some(name) = entry.enclosed_name() else {
            return Err("Archive refusée : un de ses chemins sort du dossier.".into());
        };
        if entry.is_symlink() {
            continue;
        }
        let target = to.join(name);
        let disk = |e: io::Error| format!("Installation impossible : {e}");
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(disk)?;
            continue;
        }
        fs::create_dir_all(target.parent().unwrap_or(to)).map_err(disk)?;
        let mut file = File::create(&target).map_err(disk)?;
        let written = io::copy(&mut (&mut entry).take(left + 1), &mut file).map_err(disk)?;
        left = left.checked_sub(written).ok_or("Archive trop volumineuse.")?;
    }
    Ok(())
}

// ---------------------------------------------------------------- sauvegarde

const DATA: [&str; 5] = ["reglages.json", "favoris.json", "historique.json", "productivite.json", "session.json"];
/// Bibliothèques de fichiers, jointes telles quelles.
const FOLDERS: [&str; 3] = ["fonds", "sons", "extensions"];

/// Tout sauf les mots de passe, les cookies et le profil de Chromium. Rend la taille du fichier.
pub fn backup(to: &Path, history: bool, media: bool) -> Result<u64, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Sauvegarde impossible : {e}");
    let temp = to.with_extension("partiel");
    let result = (|| {
        let mut zip = ZipWriter::new(File::create(&temp).map_err(|e| fail(&e))?);
        let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        // Images et vidéos sont déjà compressées.
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file("ferrox-sauvegarde.txt", packed).map_err(|e| fail(&e))?;
        writeln!(zip, "Ferrox {}\nLes mots de passe ne sont pas dans ce fichier.", env!("CARGO_PKG_VERSION"))
            .map_err(|e| fail(&e))?;
        let mut files: Vec<(String, bool)> =
            DATA.iter().filter(|n| history || **n != "historique.json").map(|n| ((*n).into(), true)).collect();
        for folder in FOLDERS.iter().filter(|_| media) {
            walk(folder, &mut files);
        }
        for (name, small) in files {
            let Ok(mut file) = File::open(data_dir().join(&name)) else { continue };
            zip.start_file(name, if small { packed } else { stored }.large_file(true)).map_err(|e| fail(&e))?;
            io::copy(&mut file, &mut zip).map_err(|e| fail(&e))?;
        }
        zip.finish().map_err(|e| fail(&e))?;
        fs::rename(&temp, to).map_err(|e| fail(&e))?;
        Ok(fs::metadata(to).map_or(0, |m| m.len()))
    })();
    if result.is_err() {
        _ = fs::remove_file(&temp);
    }
    result
}

fn walk(folder: &str, out: &mut Vec<(String, bool)>) {
    for entry in fs::read_dir(data_dir().join(folder)).into_iter().flatten().flatten() {
        let name = format!("{folder}/{}", entry.file_name().to_string_lossy());
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk(&name, out),
            Ok(kind) if kind.is_file() => out.push((name, folder.starts_with("extensions"))),
            _ => {}
        }
    }
}

/// Sauvegarde vérifiée, prête à remplacer les données actuelles.
pub struct Restore {
    path: PathBuf,
    names: Vec<String>,
    /// Résumé présenté avant de remplacer quoi que ce soit.
    pub summary: String,
}

pub fn check(path: &Path) -> Result<Restore, String> {
    let mut zip = open(path)?;
    if zip.index_for_name("ferrox-sauvegarde.txt").is_none() {
        return Err("Cette archive n’est pas une sauvegarde de Ferrox.".into());
    }
    let names: Vec<String> = zip.file_names().flatten().filter(|n| allowed(n)).map(Into::into).collect();
    let mut parts = Vec::new();
    for name in names.iter().filter(|n| DATA.contains(&n.as_str())) {
        let data = read_entry(&mut zip, name, MAX_FILE)?;
        let bad = |_| format!("{name} est abîmé dans cette sauvegarde. Rien n’a été changé.");
        match name.as_str() {
            "reglages.json" => {
                serde_json::from_slice::<Config>(&data).map_err(bad)?;
                parts.push("réglages".into());
            }
            "favoris.json" => {
                parts.push(format!("{} favoris", serde_json::from_slice::<Vec<Link>>(&data).map_err(bad)?.len()));
            }
            "historique.json" => {
                let pages = serde_json::from_slice::<HashMap<String, Visit>>(&data).map_err(bad)?;
                parts.push(format!("{} pages d’historique", pages.len()));
            }
            _ => _ = serde_json::from_slice::<serde_json::Value>(&data).map_err(bad)?,
        }
    }
    let walls = names.iter().filter(|n| n.starts_with("fonds/") && !n.ends_with(".mini")).count();
    if walls > 0 {
        parts.push(format!("{walls} fonds d’écran"));
    }
    Ok(Restore { path: path.into(), names, summary: parts.join(", ") })
}

/// Noms acceptés dans une sauvegarde : rien ne doit pouvoir écrire ailleurs, ni toucher au coffre.
fn allowed(name: &str) -> bool {
    let parts: Vec<Component> = Path::new(name).components().collect();
    let plain = !name.contains(['\\', ':']) && parts.iter().all(|c| matches!(c, Component::Normal(_)));
    plain
        && (DATA.contains(&name)
            || (parts.len() > 1 && FOLDERS.iter().any(|f| name.starts_with(&format!("{f}/"))) && !name.ends_with('/')))
}

pub fn restore(plan: &Restore) -> Result<(), String> {
    let mut zip = open(&plan.path)?;
    let disk = |name: &str, e: io::Error| format!("{name} : {e}");
    // Les fichiers lourds d'abord : si le disque se remplit, les réglages actuels sont encore intacts.
    let (data, files): (Vec<_>, Vec<_>) = plan.names.iter().partition(|n| DATA.contains(&n.as_str()));
    for name in files {
        let target = data_dir().join(name);
        fs::create_dir_all(target.parent().expect("dossier")).map_err(|e| disk(name, e))?;
        let temp = target.with_extension("partiel");
        let entry = zip.by_name(name).map_err(|_| format!("{name} : illisible."))?;
        File::create(&temp).and_then(|mut f| io::copy(&mut entry.take(MAX_WALL), &mut f)).map_err(|e| disk(name, e))?;
        // Un fond ou un son dont le contenu n'est pas reconnu n'est pas installé.
        let known = name.starts_with("extensions/")
            || film::file_mime(&temp).is_some()
            || film::file_sound_mime(&temp).is_some();
        if known {
            fs::rename(&temp, &target).map_err(|e| disk(name, e))?;
        } else {
            _ = fs::remove_file(&temp);
        }
    }
    for name in data {
        let data = read_entry(&mut zip, name, MAX_FILE)?;
        write_bytes(&data_dir().join(name), &data).map_err(|e| disk(name, e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("ferrox-{name}-{}.zip", std::process::id()));
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        for (name, text) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn takeout_is_read_whatever_its_language() {
        let path = zip(
            "takeout",
            &[
                ("Takeout/Chrome/Favoris.html", r#"<DL><p><DT><A HREF="https://a.fr/">A</A></DL>"#),
                (
                    "Takeout/Chrome/Historique.json",
                    r#"{"Browser History":[{"title":"B","url":"https://b.fr/","time_usec":1700000000000000}]}"#,
                ),
                (
                    "Takeout/Chrome/Moteurs.json",
                    r#"{"Search Engines":[{"short_name":"M","keyword":"m.fr","url":"https://m.fr/?q={searchTerms}&x={inputEncoding}"}]}"#,
                ),
                ("Takeout/Chrome/Extensions.json", r#"{"Extensions":[]}"#),
                ("Takeout/Mots de passe/Mots de passe.csv", "name,url,username,password\nx,https://a.fr/,u,p\n"),
                ("Takeout/Photos/album/1.json", "{}"),
            ],
        );
        let found = read_takeout(&path, &|_| {}).unwrap();
        let counts = ["favoris", "historique", "moteurs", "mots"].map(|p| found.count(p));
        assert_eq!((counts, found.engines[0].url.as_str()), ([1, 1, 1, 1], "https://m.fr/?q=%s&x="));
        assert_eq!(found.notes.len(), 1);
        assert!(check(&path).err().unwrap().contains("pas une sauvegarde"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn archives_cannot_write_elsewhere() {
        for bad in [
            "../x",
            "/etc/x",
            "fonds/../../x",
            "coffre.bin",
            "coffre.cle",
            "fonds",
            "C:/x",
            "fonds/a:b",
            "extensions/..\\x",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
        assert!(allowed("fonds/3.mini") && allowed("reglages.json") && allowed("extensions/a/b.js"));
        let path = zip("piege", &[("../../piege.txt", "x")]);
        let target = std::env::temp_dir().join(format!("ferrox-cible-{}", std::process::id()));
        assert!(extract_extension(&path, &target, 100).is_err());
        let path = zip("gros", &[("a.txt", &"x".repeat(101))]);
        assert!(extract_extension(&path, &target, 100).is_err());
        _ = fs::remove_dir_all(target);
    }
}
