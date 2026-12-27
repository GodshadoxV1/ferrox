//! Profils : un dossier de données et un processus par profil. Rien n'est partagé, ni en mémoire ni sur le disque,
//! sauf ce qu'une duplication copie à la demande.

use crate::{
    archive,
    store::{base_dir, now, write_bytes},
};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, OnceLock},
};

/// Variable qui dit à un nouveau processus quel profil ouvrir.
pub const VAR: &str = "FERROX_PROFIL";
const NAME: &str = "nom.txt";
const LOCK: &str = "ouvert";
const MAX: usize = 20;
static HELD: Mutex<Option<File>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// Date de création ; 0 pour le profil principal.
    pub id: u32,
    pub name: String,
    pub open: bool,
}

/// Profil de ce processus.
pub fn current() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| std::env::var(VAR).ok().and_then(|id| id.parse().ok()).unwrap_or(0))
}

pub fn dir(base: &Path, id: u32) -> PathBuf {
    if id == 0 { base.into() } else { base.join("Profils").join(id.to_string()) }
}

fn is_open(dir: &Path) -> bool {
    File::open(dir.join(LOCK)).is_ok_and(|file| file.try_lock().is_err())
}

fn read(base: &Path, id: u32) -> Profile {
    let dir = dir(base, id);
    let name = fs::read_to_string(dir.join(NAME)).unwrap_or_default();
    let name = match (name.trim(), id) {
        ("", 0) => "Principal".into(),
        ("", _) => "Sans nom".into(),
        (name, _) => name.into(),
    };
    Profile { id, name, open: is_open(&dir) }
}

pub fn list(base: &Path) -> Vec<Profile> {
    let found = fs::read_dir(base.join("Profils")).into_iter().flatten().flatten();
    let mut ids: Vec<u32> = found.filter_map(|e| e.file_name().to_str()?.parse().ok()).filter(|id| *id > 0).collect();
    ids.sort_unstable();
    std::iter::once(0).chain(ids).map(|id| read(base, id)).collect()
}

pub fn name() -> String {
    read(base_dir(), current()).name
}

/// Signale ce profil comme ouvert, jusqu'à [`release`] ou la fin du processus.
pub fn hold() {
    let dir = dir(base_dir(), current());
    let file = fs::create_dir_all(&dir).and_then(|()| File::create(dir.join(LOCK)));
    if let Ok(file) = file.inspect(|f| _ = f.try_lock()) {
        *HELD.lock().expect("profil") = Some(file);
    }
}

pub fn release() {
    HELD.lock().expect("profil").take();
}

pub fn rename(base: &Path, id: u32, name: &str) -> Result<(), String> {
    let dir = dir(base, id);
    if !dir.is_dir() {
        return Err("Ce profil n’existe plus.".into());
    }
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(40).collect();
    write_bytes(&dir.join(NAME), name.as_bytes()).map_err(|e| format!("Nom non enregistré : {e}"))
}

/// `from` : profil dont copier réglages, favoris, tâches, fonds, sons et extensions. Jamais l'historique, les
/// cookies ni les mots de passe.
pub fn create(base: &Path, name: &str, from: Option<u32>) -> Result<u32, String> {
    let all = list(base);
    if all.len() >= MAX {
        return Err(format!("{MAX} profils au plus."));
    }
    let id = all.iter().map(|p| p.id + 1).max().unwrap_or(1).max(now() as u32);
    let to = dir(base, id);
    let made = fs::create_dir_all(&to).map_err(|e| format!("Profil impossible à créer : {e}")).and_then(|()| {
        if let Some(from) = from {
            archive::duplicate(&dir(base, from), &to).map_err(|e| format!("Copie impossible : {e}"))?;
        }
        rename(base, id, name)
    });
    if made.is_err() {
        _ = fs::remove_dir_all(&to);
    }
    made.map(|()| id)
}

pub fn remove(base: &Path, id: u32) -> Result<(), String> {
    if id == 0 {
        return Err("Le profil principal ne se supprime pas.".into());
    }
    let dir = dir(base, id);
    if is_open(&dir) {
        return Err("Ce profil est ouvert. Fermez sa fenêtre d’abord.".into());
    }
    fs::remove_dir_all(dir).map_err(|e| format!("Suppression incomplète : {e}"))
}

/// Déjà ouvert, sa fenêtre passe devant avec un nouvel onglet : Chromium s'en charge.
pub fn open(id: u32) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let started = Command::new(exe).env(VAR, id.to_string()).spawn();
    started.map(|_| ()).map_err(|e| format!("Profil impossible à ouvrir : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_keep_their_data_apart() {
        let base = std::env::temp_dir().join(format!("ferrox-profils-{}", std::process::id()));
        fs::create_dir_all(base.join("fonds")).unwrap();
        for name in ["reglages.json", "historique.json", "session.json", "coffre.bin", "coffre.cle", "fonds/1"] {
            fs::write(base.join(name), "x").unwrap();
        }
        let empty = create(&base, " Travail\n", None).unwrap();
        let copy = create(&base, "Copie", Some(0)).unwrap();
        assert_ne!(empty, copy);
        let names: Vec<String> = list(&base).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Principal", "Travail", "Copie"]);
        assert!(!dir(&base, empty).join("reglages.json").exists());
        assert!(dir(&base, copy).join("reglages.json").exists() && dir(&base, copy).join("fonds/1").exists());
        for private in ["historique.json", "session.json", "coffre.bin", "coffre.cle"] {
            assert!(!dir(&base, copy).join(private).exists(), "{private}");
        }

        let lock = File::create(dir(&base, copy).join(LOCK)).unwrap();
        lock.try_lock().unwrap();
        assert!(remove(&base, copy).is_err() && remove(&base, 0).is_err());
        drop(lock);
        remove(&base, copy).unwrap();
        assert_eq!(list(&base).len(), 2);
        assert!(rename(&base, copy, "x").is_err() && base.join("coffre.bin").exists());
        fs::remove_dir_all(base).unwrap();
    }
}
