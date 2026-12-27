//! Ambiances sonores. Les sons sont synthétisés par `assets/ambiance.js`, dans la barre d'outils :
//! elle ne se ferme jamais, donc la musique non plus. S'y ajoutent les fichiers de l'utilisateur.

use crate::{
    store::{Config, now},
    view::{esc, icon},
    widgets::Live,
};
use std::fmt::Write;

/// Sons fournis : identifiant, nom, icône.
pub const SOUNDS: [(&str, &str, &str); 12] = [
    ("pluie", "Pluie", "pluie"),
    ("orage", "Orage", "orage"),
    ("vagues", "Vagues", "vagues"),
    ("riviere", "Rivière", "drop"),
    ("vent", "Vent", "brume"),
    ("feu", "Feu de bois", "feu"),
    ("foret", "Forêt", "feuille"),
    ("cafe", "Café", "tasse"),
    ("nuit", "Nuit d’été", "lune"),
    ("ventilateur", "Ventilateur", "gear"),
    ("brun", "Bruit brun", "onde"),
    ("blanc", "Bruit blanc", "onde"),
];

/// Mélanges fournis.
pub const MIXES: [(&str, &[(&str, u32)]); 6] = [
    ("Sous-bois", &[("foret", 65), ("vent", 25), ("riviere", 20)]),
    ("Terrasse", &[("cafe", 65), ("pluie", 25)]),
    ("Soir de pluie", &[("pluie", 70), ("feu", 45)]),
    ("Bord de mer", &[("vagues", 75), ("vent", 25)]),
    ("Bivouac", &[("feu", 60), ("nuit", 45), ("riviere", 20)]),
    ("Concentration", &[("brun", 60), ("ventilateur", 30)]),
];

pub fn known(config: &Config, id: &str) -> bool {
    SOUNDS.iter().any(|s| s.0 == id) || config.sound_files.iter().any(|f| f.id == id)
}

pub fn set(config: &mut Config, id: &str, volume: u32) {
    if volume == 0 {
        config.sounds.remove(id);
    } else if known(config, id) {
        config.sounds.insert(id.into(), volume.min(100));
    }
}

/// État envoyé au lecteur.
pub fn state(config: &Config, playing: bool, fade: bool) -> String {
    serde_json::json!({
        "volume": config.sound_volume,
        "sounds": if playing { config.sounds.clone() } else { Default::default() },
        "files": config.sound_files.iter().map(|f| &f.id).collect::<Vec<_>>(),
        "fondu": fade,
    })
    .to_string()
}

pub fn player(config: &Config, live: &Live) -> String {
    let mut out = format!(
        r#"<h3>Ambiance</h3><div class="commandes"><button class="rond fort" data-a="ambiance" aria-pressed="{}" title="{label}" aria-label="{label}">{}</button><input type="range" min="0" max="100" value="{}" data-i="son-general" aria-label="Volume général"></div><div class="defile">"#,
        live.playing,
        icon(if live.playing { "pause" } else { "lecture" }),
        config.sound_volume,
        label = if live.playing { "Mettre en pause" } else { "Lire" },
    );
    let own = config.sound_files.iter().map(|f| (f.id.as_str(), f.name.as_str(), "note"));
    for (id, name, image) in SOUNDS.into_iter().chain(own) {
        let (id, name) = (esc(id), esc(name));
        let volume = config.sounds.get(&id).copied().unwrap_or(0);
        _ = write!(
            out,
            r#"<div class="son{}"><button data-a="son" data-v="{id}" aria-pressed="{}">{}<span class="coupe">{name}</span></button><input type="range" min="0" max="100" value="{volume}" data-i="son:{id}" aria-label="Volume : {name}">{}</div>"#,
            if volume > 0 { " actif" } else { "" },
            volume > 0,
            icon(image),
            if image == "note" {
                format!(
                    r#"<button class="x" data-a="son-moins" data-v="{id}" aria-label="Retirer {name}">{}</button>"#,
                    icon("x")
                )
            } else {
                String::new()
            },
        );
    }
    out += r#"</div><div class="melanges">"#;
    for (name, _) in MIXES {
        _ = write!(out, r#"<button class="puce" data-a="melange" data-v="{name}">{name}</button>"#);
    }
    for mix in &config.mixes {
        let name = esc(&mix.name);
        _ = write!(
            out,
            r#"<span class="puce"><button data-a="melange" data-v="{name}">{name}</button><button class="x" data-a="melange-moins" data-v="{name}" aria-label="Supprimer {name}">{}</button></span>"#,
            icon("x")
        );
    }
    let left = live.sound_end.saturating_sub(now()).div_ceil(60);
    let sleep: String = [0, 15, 30, 60, 90]
        .iter()
        .map(|n| {
            let name = if *n == 0 { "Sans arrêt".into() } else { format!("{n} min") };
            let on = (*n == 0) == (live.sound_end == 0) && (*n == 0 || (left <= *n && left + 15 > *n));
            format!(r#"<option value="{n}"{}>{name}</option>"#, if on { " selected" } else { "" })
        })
        .collect();
    out + &format!(
        r#"</div><div class="pied"><label>Arrêt après <select data-i="son-arret" aria-label="Arrêt automatique">{sleep}</select></label><input id="melange-nom" class="champ" data-touches="melange-plus" placeholder="Enregistrer ce mélange" aria-label="Nom du mélange, puis Entrée" maxlength="40" autocomplete="off"><label class="btn">Vos fichiers…<input type="file" multiple data-i="son-fichier"></label></div>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_sounds_play() {
        let mut config = Config::default();
        set(&mut config, "pluie", 250);
        set(&mut config, "piege", 50);
        assert_eq!(config.sounds.iter().map(|(k, v)| (k.as_str(), *v)).collect::<Vec<_>>(), [("pluie", 100)]);
        assert!(
            !state(&config, false, false).contains("pluie") && state(&config, true, false).contains(r#""pluie":100"#)
        );
        set(&mut config, "pluie", 0);
        assert!(config.sounds.is_empty());
        for (name, list) in MIXES {
            assert!(list.iter().all(|(id, _)| known(&config, id)), "{name}");
        }
    }
}
