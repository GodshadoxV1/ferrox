//! Raccourcis clavier : ceux d'origine, et ceux que l'utilisateur a changés.
//!
//! Une combinaison s'écrit `ctrl+alt+maj+<code>`, avec les codes de touche virtuels de Chromium.

use crate::{store::Config, view::MAC};
use std::collections::BTreeMap;

pub struct Action {
    pub id: &'static str,
    pub name: &'static str,
    /// Raccourci d'origine, tel qu'affiché hors de macOS.
    default: &'static str,
}

const fn action(id: &'static str, name: &'static str, default: &'static str) -> Action {
    Action { id, name, default }
}

pub const ACTIONS: [Action; 37] = [
    action("nouveau", "Nouvel onglet", "Ctrl+T"),
    action("prive", "Nouvel onglet privé", "Ctrl+Maj+N"),
    action("rouvrir", "Rouvrir l’onglet fermé", "Ctrl+Maj+T"),
    action("fermer-actif", "Fermer l’onglet", "Ctrl+W"),
    action("onglet-apres", "Onglet suivant", "Ctrl+Tab"),
    action("onglet-avant", "Onglet précédent", "Ctrl+Maj+Tab"),
    action("dupliquer", "Dupliquer l’onglet", ""),
    action("epingler", "Épingler ou détacher l’onglet", ""),
    action("muet", "Couper ou rendre le son", ""),
    action("onglets-cote", "Onglets en haut ou sur le côté", ""),
    action("adresse", "Barre d’adresse", "Ctrl+L"),
    action("commande", "Commandes", "Ctrl+K"),
    action("recharger", "Recharger", "Ctrl+R"),
    action("recharger-fort", "Recharger sans le cache", "Ctrl+Maj+R"),
    action("accueil", "Page d’accueil", ""),
    action("favori", "Ajouter aux favoris", "Ctrl+D"),
    action("bande-trouver", "Rechercher dans la page", "Ctrl+F"),
    action("imprimer", "Imprimer", "Ctrl+P"),
    action("capture", "Capturer ce qui est affiché", "Ctrl+Maj+S"),
    action("capture-page", "Capturer toute la page", ""),
    action("source", "Code source", "Ctrl+U"),
    action("outils-dev", "Outils de développement", "Ctrl+Maj+I"),
    action("plein-ecran", "Plein écran", "F11"),
    action("zoom-plus", "Agrandir la page", "Ctrl++"),
    action("zoom-moins", "Réduire la page", "Ctrl+-"),
    action("zoom-zero", "Taille réelle", "Ctrl+0"),
    action("page:history", "Historique", if MAC { "Ctrl+Y" } else { "Ctrl+H" }),
    action("page:bookmarks", "Favoris", "Ctrl+Maj+O"),
    action("page:downloads", "Téléchargements", "Ctrl+J"),
    action("page:tableau", "Tableau de bord", "Maj+Échap"),
    action("page:settings", "Réglages", "Ctrl+,"),
    action("clair-sombre", "Clair ou sombre", ""),
    action("accueil-suivant", "Page d’accueil suivante", ""),
    action("fond-precedent", "Fond d’écran précédent", ""),
    action("fond-suivant", "Fond d’écran suivant", ""),
    action("ambiance", "Lire ou arrêter l’ambiance", ""),
    action("quitter", "Quitter", "Ctrl+Q"),
];

pub const NUMBERS: [&str; 9] = ["n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9"];

/// Action d'une frappe, et si elle passe avant la page.
pub fn find(changed: &BTreeMap<String, String>, key: i32, modifiers: u32) -> Option<(&'static str, bool)> {
    if !changed.is_empty() {
        let combo = combo(key, modifiers);
        if let Some(action) = combo.and_then(|c| ACTIONS.iter().find(|a| changed.get(a.id) == Some(&c))) {
            return Some((action.id, true)); // choisi exprès : aucun site ne doit le confisquer
        }
    }
    shortcut(key, modifiers).filter(|(action, _)| !changed.contains_key(*action))
}

/// Combinaison d'une frappe ; rien pour une touche de modification, ni pour une lettre seule,
/// qui empêcherait d'écrire.
pub fn combo(key: i32, modifiers: u32) -> Option<String> {
    let down = |bit: u32| modifiers & (1 << bit) != 0;
    let (shift, alt, main) = (down(1), down(3), if MAC { down(7) } else { down(2) });
    if matches!(key, 0..=8 | 0x10..=0x14 | 0x1B | 0x5B..=0x5D | 0x90 | 0x91 | 0xA0..=0xA5) || key > 0xFE {
        return None;
    }
    // AltGr arrive comme Ctrl+Alt sous Windows : ce serait un caractère, pas un raccourci.
    if (main && alt && !MAC) || !(main || alt || (0x70..=0x87).contains(&key)) {
        return None;
    }
    let mut out = String::new();
    for (on, name) in [(main, "ctrl+"), (alt, "alt+"), (shift, "maj+")] {
        if on {
            out += name;
        }
    }
    Some(out + &key.to_string())
}

/// Combinaison en clair.
fn readable(combo: &str) -> String {
    let (mods, key) = combo.rsplit_once('+').map_or(("", combo), |(m, k)| (m, k));
    let key: i32 = key.parse().unwrap_or(0);
    let name = match key {
        0x09 => "Tab".into(),
        0x0D => "Entrée".into(),
        0x20 => "Espace".into(),
        0x21 => "Page préc.".into(),
        0x22 => "Page suiv.".into(),
        0x23 => "Fin".into(),
        0x24 => "Début".into(),
        0x25 => "←".into(),
        0x26 => "↑".into(),
        0x27 => "→".into(),
        0x28 => "↓".into(),
        0x2D => "Inser".into(),
        0x2E => "Suppr".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from(key as u8).to_string(),
        0x60..=0x69 => format!("Pavé {}", key - 0x60),
        0x70..=0x87 => format!("F{}", key - 0x6F),
        0xBB => "+".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        _ => format!("Touche {key}"),
    };
    let mods = mods.split('+').filter(|m| !m.is_empty()).map(|m| match m {
        "ctrl" => "Ctrl+",
        "alt" => "Alt+",
        _ => "Maj+",
    });
    mods.collect::<String>() + &name
}

/// Raccourci affiché pour une action ; vide si elle n'en a pas.
pub fn label(config: &Config, id: &str) -> String {
    let text = match config.keys.get(id) {
        Some(combo) if combo.is_empty() => String::new(),
        Some(combo) => readable(combo),
        None => ACTIONS.iter().find(|a| a.id == id).map_or(String::new(), |a| a.default.into()),
    };
    if MAC { text.replace("Ctrl+", "⌘").replace("Maj+", "⇧").replace("Alt+", "⌥") } else { text }
}

/// Enregistre une combinaison et la retire à l'action qui l'avait.
pub fn assign(config: &mut Config, id: &str, combo: &str) {
    if ACTIONS.iter().any(|a| a.id == id) {
        config.keys.retain(|_, c| c != combo || c.is_empty());
        config.keys.insert(id.into(), combo.into());
    }
}

/// Raccourcis lus dans un fichier : actions connues et combinaisons bien formées seulement.
pub fn clean(keys: &mut BTreeMap<String, String>) {
    keys.retain(|id, combo| {
        let key = combo.rsplit('+').next().unwrap_or_default();
        ACTIONS.iter().any(|a| a.id == id) && (combo.is_empty() || key.parse::<u8>().is_ok())
    });
}

/// Table d'origine.
fn shortcut(key: i32, modifiers: u32) -> Option<(&'static str, bool)> {
    let down = |bit: u32| modifiers & (1 << bit) != 0;
    let (shift, ctrl, alt) = (down(1), down(2), down(3));
    let main = if MAC { down(7) } else { ctrl };
    // AltGr arrive comme Ctrl+Alt sous Windows : ne jamais y voir un raccourci.
    let action = match (key, main && !alt, shift) {
        (0x54, true, false) => ("nouveau", true),
        (0x54, true, true) => ("rouvrir", true),
        (0x4E, true, false) => ("nouveau", true),
        (0x4E, true, true) => ("prive", true),
        (0x57, true, _) => ("fermer-actif", true),
        (0x51, true, _) => ("quitter", true),
        (0x4C, true, false) => ("adresse", true),
        (0x4B, true, false) => ("commande", false),
        (0x52, true, false) => ("recharger", false),
        (0x52, true, true) => ("recharger-fort", false),
        (0x46, true, false) => ("bande-trouver", false),
        (0x47, true, false) => ("trouver-apres", false),
        (0x47, true, true) => ("trouver-avant", false),
        (0x50, true, false) => ("imprimer", false),
        (0x44, true, false) => ("favori", false),
        (0x48, true, false) if !MAC => ("page:history", false),
        (0x59, true, false) if MAC => ("page:history", false),
        (0x4F, true, true) => ("page:bookmarks", false),
        (0x4A, true, false) => ("page:downloads", false),
        (0xBC, true, _) => ("page:settings", false),
        (0x55, true, false) => ("source", false),
        (0x49, true, true) => ("outils-dev", false),
        (0xBB | 0x6B, true, _) => ("zoom-plus", false),
        (0xBD | 0x6D, true, _) => ("zoom-moins", false),
        (0x30 | 0x60, true, false) => ("zoom-zero", false),
        (0xDB, true, false) if MAC => ("precedent", false),
        (0xDD, true, false) if MAC => ("suivant", false),
        (n @ 0x31..=0x39, true, false) => (NUMBERS[(n - 0x31) as usize], false),
        (0x09, _, back) if ctrl && !alt => (if back { "onglet-avant" } else { "onglet-apres" }, true),
        (0x21, _, false) if ctrl => ("onglet-avant", true),
        (0x22, _, false) if ctrl => ("onglet-apres", true),
        (0x25, false, false) if alt && !ctrl && !MAC => ("precedent", false),
        (0x27, false, false) if alt && !ctrl && !MAC => ("suivant", false),
        (0x49, false, _) if alt && down(7) && MAC => ("outils-dev", false),
        (0x74, _, _) => ("recharger", false),
        (0x75, _, _) => ("adresse", false),
        (0x72, _, back) => (if back { "trouver-avant" } else { "trouver-apres" }, false),
        (0x7A, _, _) => ("plein-ecran", false),
        (0x7B, _, _) => ("outils-dev", false),
        _ => return None,
    };
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u32 = 1 << 2;
    const ALT: u32 = 1 << 3;
    const SHIFT: u32 = 1 << 1;

    #[test]
    fn shortcuts() {
        if !MAC {
            assert_eq!(shortcut(0x54, CTRL), Some(("nouveau", true)));
            assert_eq!(shortcut(0x46, CTRL), Some(("bande-trouver", false)));
            assert_eq!(shortcut(0x33, CTRL), Some(("n3", false)));
            // AltGr+3 (« # » en AZERTY) reste une frappe normale.
            assert_eq!(shortcut(0x33, CTRL | ALT), None);
            assert_eq!(shortcut(0x25, ALT), Some(("precedent", false)));
        }
        assert_eq!(shortcut(0x09, CTRL | SHIFT), Some(("onglet-avant", true)));
        assert_eq!(shortcut(0x54, 0), None);
    }

    #[test]
    fn a_changed_shortcut_replaces_the_old_one() {
        if MAC {
            return;
        }
        let mut config = Config::default();
        assert_eq!((combo(0x41, 0), combo(0x11, CTRL), combo(0x33, CTRL | ALT)), (None, None, None));
        let new = combo(0x42, CTRL | SHIFT).unwrap();
        assign(&mut config, "nouveau", &new);
        assert_eq!(find(&config.keys, 0x42, CTRL | SHIFT), Some(("nouveau", true)));
        assert_eq!(find(&config.keys, 0x54, CTRL), None);
        assert_eq!(label(&config, "nouveau"), "Ctrl+Maj+B");
        assign(&mut config, "prive", &new);
        assert_eq!(find(&config.keys, 0x42, CTRL | SHIFT), Some(("prive", true)));
        assert_eq!(find(&config.keys, 0x54, CTRL), Some(("nouveau", true)));
        assign(&mut config, "prive", "");
        assert_eq!((find(&config.keys, 0x4E, CTRL | SHIFT), label(&config, "prive").as_str()), (None, ""));
        config.keys.insert("piege".into(), "x".into());
        clean(&mut config.keys);
        assert_eq!(config.keys.len(), 1);
    }
}
