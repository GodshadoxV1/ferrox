//! Rendu HTML de l'interface. Aucune dépendance à CEF : des données en entrée, du texte en sortie.
//! Tout texte venant du web (titres, adresses) passe par [`esc`].

use crate::{
    ext::Extension,
    focus::Phase,
    keys,
    langue::tr,
    modules,
    nav::{self, Suggestion},
    profiles::Profile,
    shield::{self, Counts},
    store::{Config, Group, Link, Space, Store, luminance},
    vault::Login,
};
use std::fmt::Write;

pub const MAC: bool = cfg!(target_os = "macos");
pub const MARKS_H: i32 = 32;
pub const BAND_H: i32 = 44;
pub const ROW_H: i32 = 34;

pub fn tabs_h(config: &Config) -> i32 {
    if config.side_tabs { 0 } else { [36, 42, 48][config.density.min(2) as usize] }
}

pub fn bar_h(config: &Config) -> i32 {
    [40, 46, 52][config.density.min(2) as usize]
}

pub fn esc(text: &str) -> String {
    text.chars().fold(String::with_capacity(text.len()), |mut out, c| {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#39;",
            _ => out.push(c),
        }
        out
    })
}

pub fn icon(name: &str) -> String {
    let path = match name {
        "back" => "M10 3 5 8l5 5",
        "forward" => "m6 3 5 5-5 5",
        "reload" => "M13 8a5 5 0 1 1-1.6-3.7M13 2v3h-3",
        "x" => "m4 4 8 8M12 4l-8 8",
        "plus" => "M8 3v10M3 8h10",
        "image" => "M2.5 3h11v10h-11zM2.5 11l3.5-3.5 3 3 2-2 2.5 2.5M10.5 5.500v.1",
        "home" => "M2.5 7.5 8 3l5.5 4.5M4 6.5V13h8V6.5",
        "star" => "m8 2 1.8 3.8 4.2.6-3 2.9.7 4.2L8 11.5l-3.7 2 .7-4.2-3-2.9 4.2-.6z",
        "menu" => "M3 4.5h10M3 8h10M3 11.5h10",
        "down" => "M8 2.5v7.5M4.5 7 8 10.5 11.5 7M3 13.5h10",
        "lock" => "M4 7.5h8v6H4zM5.5 7.5V5a2.5 2.5 0 0 1 5 0v2.5",
        "alert" => "M8 2.5 14 13H2zM8 6.5v3M8 11.3v.1",
        "search" | "web" => "M7 2.5a4.5 4.5 0 1 1 0 9 4.5 4.5 0 0 1 0-9M10.3 10.3l3.2 3.2",
        "history" => "M8 2.5a5.5 5.5 0 1 1 0 11 5.5 5.5 0 0 1 0-11M8 5v3.2l2 1.3",
        "url" => {
            "M8 2.5a5.5 5.5 0 1 1 0 11 5.5 5.5 0 0 1 0-11M2.5 8h11M8 2.5c-3.6 3.6-3.6 7.4 0 11 3.6-3.6 3.6-7.4 0-11"
        }
        "mask" => {
            "M2 6c4-1.5 8-1.5 12 0-.3 4-1.8 5.5-3.5 5.5C9 11.5 9 10 8 10s-1 1.5-2.5 1.5C3.800 11.5 2.300 10 2 6M5 7.700h1.500M9.500 7.700H11"
        }
        "module" => {
            "M2.5 2.5h4.500v4.500H2.500zM9 2.500h4.500v4.500H9zM2.500 9h4.500v4.500H2.500zM11.250 9v4.500M9 11.250h4.500"
        }
        "drop" => "M8 2.500c2.500 3 4 4.800 4 6.800a4 4 0 0 1-8 0c0-2 1.500-3.800 4-6.800",
        "gear" => "M3 5h6M12 5h1M3 11h1M7 11h6M10.500 3.500v3M5.500 9.500v3",
        "find" => "M3 4h10M3 8h5M3 12h3M11 7.500a2 2 0 1 1 0 4 2 2 0 0 1 0-4M12.500 11l1.500 1.500",
        "print" => "M4.500 6V2.500h7V6M4.500 11H2.500V6h11v5h-2M4.500 9.500h7v4h-7z",
        "code" => "M5.500 4.500 2 8l3.500 3.500M10.500 4.500 14 8l-3.500 3.500",
        "zoom" => "M3 6V3h3M10 3h3v3M13 10v3h-3M6 13H3v-3",
        "exit" => "M6.500 3H3v10h3.500M10 5l3 3-3 3M13 8H6.500",
        "min" => "M3 8h10",
        "lecture" => "M5 3v10l8-5z",
        "play" => "M5 3.5v9l7.500-4.500z",
        "pause" => "M5.5 3.5v9M10.5 3.5v9",
        "stop" => "M4 4h8v8H4z",
        "tasse" => "M3 6h8v4a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3zM11 7h1a1.500 1.500 0 0 1 0 3.500h-1M5.500 2v2M8.500 2v2",
        "coche" => "m3.500 8.500 3 3 6-7",
        "note" => {
            "M6 12V3.500l7-1V11M6 12a1.700 1.500 0 1 1-3.400 0A1.700 1.500 0 0 1 6 12M13 11a1.700 1.500 0 1 1-3.400 0A1.700 1.500 0 0 1 13 11"
        }
        "cle" => "M10.500 2.500a3 3 0 1 1-2.300 5L3 12.500V14h2v-1.500h1.500V11H8l1.200-1.300M11 5.400v.1",
        "crayon" => "M3 13l.7-3L11 2.700 13.300 5 6 12.300z",
        "epingle" => "M6 2.500h4M6.500 2.500V7L4.500 9.500h7L9.500 7V2.500M8 9.500V14",
        "copie" => "M5.500 5.500h8v8h-8zM3.500 10.500h-1v-8h8v1",
        "couches" => "M8 2.500 14 5.500l-6 3-6-3zM2.500 8.500 8 11.300l5.500-2.800M2.500 11 8 13.800 13.500 11",
        "puzzle" => "M6 3.500a1.500 1.500 0 0 1 3 0V5h3.500v3H11a1.500 1.500 0 0 0 0 3h1.500v2.500h-10V5H6z",
        "bouclier" => "M8 2 3 4v4c0 3 2 5 5 6 3-1 5-3 5-6V4z",
        "clavier" => "M2 4.500h12v7H2zM4.500 7v.1M7 7v.1M9.500 7v.1M12 7v.1M5 9.500h6",
        "archive" => "M2.500 3h11v3h-11zM3.500 6v7h9V6M6.500 8.500h3",
        "info" => "M8 2.500a5.500 5.500 0 1 1 0 11 5.500 5.500 0 0 1 0-11M8 7.500v3.500M8 5v.1",
        "oeil" => {
            "M1.500 8s2.500-4.500 6.500-4.500S14.500 8 14.500 8s-2.500 4.500-6.500 4.500S1.500 8 1.500 8M8 6a2 2 0 1 1 0 4 2 2 0 0 1 0-4"
        }
        "batterie" => "M2.500 5h9.500v6H2.500ZM14 7v2",
        "profil" => {
            "M8 2.500a2.750 2.750 0 1 0 0 5.500 2.750 2.750 0 0 0 0-5.500M3 13.500c.4-2.700 2.400-4 5-4s4.600 1.300 5 4"
        }
        "panneau" => "M2.500 3.500h11v9h-11zM9.500 3.500v9",
        "note-page" => "M4 2.500h8v11H4zM6 5.500h4M6 8h4M6 10.500h2",
        "poubelle" => "M3 4.500h10M6.500 4.500V3h3v1.500M4.500 4.500l.6 8.500h5.800l.6-8.500M7 7v3.500M9 7v3.500",
        "cible" => "M8 2.500a5.500 5.500 0 1 1 0 11 5.500 5.500 0 0 1 0-11M8 6a2 2 0 1 1 0 4 2 2 0 0 1 0-4",
        "coeur" => {
            "M8 13.500C2 9.500 2 6.500 3.200 4.800 4.600 3 7 3.300 8 5.300c1-2 3.400-2.300 4.800-.5C14 6.500 14 9.500 8 13.500"
        }
        "muet" => "M2.500 6v4H5l3.500 3V3L5 6zM11 6.500l3 3M14 6.500l-3 3",
        "son" => "M2.500 6v4H5l3.500 3V3L5 6zM11 6a3 3 0 0 1 0 4M12.500 4a5.500 5.500 0 0 1 0 8",
        "tab" => "M2.500 4.500h11v8h-11zM2.500 7h11M7 4.500V7",
        "sablier" => {
            "M4.500 2.500h7M4.500 13.500h7M5.500 2.500c0 3 5 3.500 5 5.500s-5 2.500-5 5.500M10.500 2.500c0 3-5 3.500-5 5.500s5 2.500 5 5.500"
        }
        "feuille" => "M3 13c0-7 4-10 10.500-10C13.500 9.500 10.500 13 6 12M3 13.500 9 7",
        "manette" => {
            "M4.500 5h7a3 3 0 0 1 3 3.500c0 2-.6 3.500-1.800 3.500-1 0-1.500-1.500-2.200-1.500h-5c-.7 0-1.200 1.500-2.200 1.500-1.200 0-1.800-1.500-1.800-3.500a3 3 0 0 1 3-3.500M5 7v2.500M3.700 8.200h2.600M10.800 7.500v.1M11.800 9v.1"
        }
        "commande" => "m4 4.500 3.500 3.500L4 11.500M8.500 12h4",
        "soleil" => {
            "M8 5a3 3 0 1 1 0 6 3 3 0 0 1 0-6M8 1.500v1M8 13.500v1M1.500 8h1M13.500 8h1M3.400 3.400l.7.7M11.900 11.900l.7.7M3.400 12.600l.7-.7M11.900 4.100l.7-.7"
        }
        "lune" => "M12.500 9.500A5 5 0 0 1 6.500 3.500a5.200 5.200 0 1 0 6 6",
        "nuage" => "M5 12.500a3 3 0 0 1 0-6 3.800 3.800 0 0 1 7.200 1A2.500 2.500 0 0 1 12 12.500z",
        "eclaircie" => {
            "M6.500 13a2.300 2.300 0 0 1 0-4.600 3 3 0 0 1 5.600.8A1.900 1.900 0 0 1 12 13zM3.500 8.500a3 3 0 1 1 5-3M6 1v1M1.500 5.500h1M2.800 2.300l.7.7"
        }
        "pluie" => {
            "M5 9.500a2.800 2.800 0 0 1 0-5.600 3.600 3.600 0 0 1 6.900 1A2.300 2.300 0 0 1 12 9.500zM5.500 11.500l-.7 2M8.300 11.500l-.7 2M11 11.500l-.7 2"
        }
        "neige" => {
            "M5 9.500a2.800 2.800 0 0 1 0-5.600 3.600 3.600 0 0 1 6.900 1A2.300 2.300 0 0 1 12 9.500zM5 12v.1M8 13.500v.1M11 12v.1"
        }
        "orage" => {
            "M5 9.500a2.800 2.800 0 0 1 0-5.600 3.600 3.600 0 0 1 6.900 1A2.300 2.300 0 0 1 12 9.500M8.500 8l-2 3h3l-2 3"
        }
        "brume" => {
            "M2 5h8a1.800 1.800 0 1 0-1.700-2.300M2 8h10.500a1.800 1.800 0 1 1-1.700 2.400M2 11h5.500a1.500 1.500 0 1 1-1.400 2"
        }
        "vagues" => {
            "M1.500 6c2-2 3.500-2 5 0s3.500 2 5 0c1-1.200 2-1.500 3-1.200M1.500 11c2-2 3.500-2 5 0s3.500 2 5 0c1-1.200 2-1.500 3-1.200"
        }
        "feu" => {
            "M8 14c-2.800 0-4.500-1.800-4.500-4 0-2.800 2.500-3.500 2.500-7 3 1 3 4 3 4s1-.5 1-1.500c1.500 1.300 2.500 2.800 2.500 4.500 0 2.200-1.700 4-4.500 4"
        }
        "onde" => "M2 8h1.500L5 4l2.500 8L10 5.500 11.500 8H14",
        "max" => "M3.500 3.500h9v9h-9z",
        _ => "",
    };
    format!(r#"<svg viewBox="0 0 16 16" aria-hidden="true"><path d="{path}"/></svg>"#)
}

/// Bouton-icône avec libellé accessible.
pub fn tool(action: &str, name: &str, label: &str, enabled: bool) -> String {
    let disabled = if enabled { "" } else { " disabled" };
    let icon = icon(name);
    format!(r#"<button class="ico" data-a="{action}" title="{label}" aria-label="{label}"{disabled}>{icon}</button>"#)
}

pub fn letter(link: &Link) -> String {
    let c = nav::host(&link.url).chars().next().unwrap_or('•').to_uppercase().to_string();
    format!(r#"<span class="lettre">{}</span>"#, esc(&c))
}

// ---------------------------------------------------------------- apparence

/// `custom` : inclure le CSS de l'utilisateur. La page Réglages s'en passe, pour rester réparable.
pub fn css(config: &Config, custom: bool) -> String {
    let t = config.current_theme();
    let light = luminance(&t.accent);
    let on_accent = if (1.05 / (light + 0.05)) >= ((light + 0.05) / 0.055) { "#ffffff" } else { "#111111" };
    let font: String = config.font.chars().filter(|c| c.is_alphanumeric() || " -,".contains(*c)).collect();
    let font = if font.trim().is_empty() { String::new() } else { format!("{font}, ") };
    format!(
        ":root{{--cadre:{};--barre:{};--champ:{};--texte:{};--accent:{};--sur-accent:{on_accent};\
         --police:{font}system-ui,'Segoe UI',sans-serif;--taille:{}px;--rayon:{}px;--h-onglets:{}px;--h-barre:{}px;\
         --voile:{}%;--flou-fond:{}px;--clarte:{}%;--couleurs:{}%;--fond:{};--bord:{}px;--verre-flou:{}px;--verre-part:{}%;color-scheme:{}}}\n{}",
        t.frame,
        t.bar,
        t.field,
        t.text,
        t.accent,
        config.font_size.clamp(11, 18),
        config.radius.min(20),
        tabs_h(config),
        bar_h(config),
        config.wallpaper_dim.min(90),
        config.wall_blur.min(60),
        config.wall_light.clamp(30, 170),
        config.wall_color.min(200),
        match config.current_wall() {
            Some(wall) => format!(
                "'{}{} {}'",
                if wall.video { "video" } else { "image" },
                if config.wall_motion { "" } else { " fixe" },
                wall.id
            ),
            None => "none".into(),
        },
        config.border.min(4),
        config.glass_blur.min(40),
        config.glass_opacity.min(100),
        if t.is_dark() { "dark" } else { "light" },
        if custom { config.css.replace("</", "<\\/") } else { String::new() },
    )
}

pub fn classes(config: &Config, view: &str) -> String {
    let mut out = format!("style-{} mod-{}", esc(&config.tab_style), modules::current(config).id);
    for (on, class) in [
        (MAC && !config.native_frame, " mac"),
        (config.side_tabs, " vertical"),
        (config.current_wall().is_some(), " fond"),
        (!config.animations, " calme"),
        (!["haut", "cote", "pop", "newtab"].contains(&view), " page"),
    ] {
        if on {
            out += class;
        }
    }
    out
}

pub const PAGES: [(&str, &str); 12] = [
    ("newtab", "Nouvel onglet"),
    ("settings", "Réglages"),
    ("history", "Historique"),
    ("bookmarks", "Favoris"),
    ("downloads", "Téléchargements"),
    ("passwords", "Mots de passe"),
    ("tableau", "Tableau de bord"),
    ("notes", "Notes"),
    ("capture", "Capture"),
    ("welcome", "Bienvenue"),
    ("focus", "Concentration"),
    ("error", "Page indisponible"),
];

/// Document complet d'une vue ; son contenu arrive ensuite, poussé par l'application.
pub fn shell(view: &str, css: &str, classes: &str, token: &str, nonce: &str, language: &str) -> Option<String> {
    let body = match view {
        "haut" => concat!(
            r#"<div id="rangee" class="rangee"></div><div class="barre"><div id="nav" class="groupe"></div>"#,
            r#"<div class="omni"><span id="etat" class="etat"></span><input id="url" data-i="omni" data-touches="omni-touche" "#,
            r#"spellcheck="false" autocomplete="off" placeholder="Rechercher ou saisir une adresse" aria-label="Adresse">"#,
            r#"<span id="etoile" class="groupe"></span></div><div id="outils" class="groupe"></div></div>"#,
            r#"<div id="favoris" class="favoris"></div><div id="bandeau" class="bandeau" role="status"></div>"#
        ),
        "cote" => r#"<div id="colonne" class="colonne"></div>"#,
        "pop" => r#"<div id="pop"></div>"#,
        "newtab" => concat!(
            r#"<div id="film"></div><main id="contenu" class="grille"></main><div id="outils-edition" class="edition-barre" hidden>"#,
            r#"<span>Glissez pour déplacer, le coin pour agrandir. Clavier : flèches, puis Maj + flèches.</span>"#,
            r#"<button class="btn" data-a="widgets-defaire">Annuler</button><button class="btn" id="edition-ajout">Ajouter…</button><button class="btn fort" id="edition-fin">Terminé</button></div>"#,
            r#"<aside id="panneau" class="panneau" aria-label="Personnaliser" inert></aside>"#,
            r#"<button id="tiroir" class="tiroir" aria-controls="panneau" aria-expanded="false" aria-label="Personnaliser cette page" title="Personnaliser cette page">"#,
            r#"<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.500 3v10M13.500 8H6M9 5 6 8l3 3"/></svg></button>"#
        ),
        _ => r#"<main id="contenu"></main>"#,
    };
    let title = match view {
        "haut" | "cote" | "pop" => "Ferrox",
        _ => PAGES.iter().find(|p| p.0 == view)?.1,
    };
    let extra = match view {
        "newtab" => include_str!("../assets/accueil.js"),
        "haut" => include_str!("../assets/ambiance.js"),
        "capture" => include_str!("../assets/capture.js"),
        _ => "",
    };
    Some(format!(
        r#"<!doctype html><html lang="{language}" class="{classes}" data-vue="{view}" data-jeton="{token}"><head><meta charset="utf-8"><title>{title}</title><style>{}{}</style><style id="theme">{css}</style></head><body>{body}<script nonce="{nonce}">{}{}{extra}</script></body></html>"#,
        concat!(include_str!("../assets/style.css"), include_str!("../assets/accueil.css")),
        include_str!("../assets/modules.css"),
        crate::langue::script(language),
        include_str!("../assets/pont.js"),
    ))
}

// ---------------------------------------------------------------- fenêtre

#[derive(Clone, Default)]
pub struct TabInfo {
    pub id: u32,
    pub url: String,
    pub title: String,
    pub icon: String,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub private: bool,
    pub asleep: bool,
    pub pinned: bool,
    pub muted: bool,
    /// Temporaire : fermé après une demi-heure sans y revenir, jamais restauré.
    pub brief: bool,
    /// Groupe d'onglets, 0 pour aucun.
    pub group: u32,
    pub space: u32,
}

impl TabInfo {
    pub fn label(&self) -> &str {
        match (self.title.is_empty(), nav::short(&self.url)) {
            (false, _) => &self.title,
            (true, "") => tr("Nouvel onglet"),
            (true, url) => url,
        }
    }

    /// Adresse affichée : vide pour la page d'accueil.
    pub fn shown_url(&self) -> &str {
        if self.url.starts_with("ferrox://newtab") { "" } else { &self.url }
    }
}

fn tab(t: &TabInfo, active: u32, color: &str) -> String {
    let mark = if t.loading {
        r#"<span class="charge"></span>"#.into()
    } else if t.private {
        format!(r#"<span class="fav prive">{}</span>"#, icon("mask"))
    } else {
        let image = if t.icon.is_empty() {
            String::new()
        } else {
            format!(r#"<img src="{}" alt="" referrerpolicy="no-referrer" draggable="false">"#, esc(&t.icon))
        };
        // L'image recouvre le globe ; si elle échoue, il reste visible.
        format!(r#"<span class="fav">{}{image}</span>"#, if t.icon.is_empty() { icon("url") } else { String::new() })
    };
    let mut class = String::new();
    for (on, name) in [
        (t.id == active, " actif"),
        (t.asleep, " dort"),
        (t.brief, " bref"),
        (t.pinned, " epingle"),
        (!color.is_empty(), " groupe-de"),
    ] {
        if on {
            class += name;
        }
    }
    let muted = if t.muted {
        format!(r#"<span class="muet" title="Son coupé">{}</span>"#, icon("muet"))
    } else {
        String::new()
    };
    let close = if t.pinned {
        String::new()
    } else {
        format!(
            r#"<button class="x" data-a="fermer" data-id="{}" aria-label="Fermer l’onglet">{}</button>"#,
            t.id,
            icon("x")
        )
    };
    let middle = if t.pinned { "" } else { r#" data-m="fermer""# };
    let style = if color.is_empty() { String::new() } else { format!(r#" style="--groupe:{color}""#) };
    format!(
        r#"<div class="onglet{class}"{style} role="tab" aria-selected="{}" tabindex="0" draggable="true" data-glisse data-a="onglet"{middle} data-d="menu-onglet" data-id="{id}" title="{label}">{mark}{muted}<span class="titre coupe">{label}</span>{close}</div>"#,
        t.id == active,
        id = t.id,
        label = esc(t.label()),
    )
}

/// Couleurs de groupe : `Group::color` est un rang dans cette liste, jamais du CSS venu d'ailleurs.
pub const GROUP_COLORS: [(&str, &str); 6] = [
    ("#e5663f", "Orange"),
    ("#3b8ff0", "Bleu"),
    ("#46a758", "Vert"),
    ("#d6409f", "Rose"),
    ("#8b7cf6", "Violet"),
    ("#d9a514", "Jaune"),
];

pub fn group_color(group: &Group) -> &'static str {
    GROUP_COLORS.iter().find(|c| c.0 == group.color).unwrap_or(&GROUP_COLORS[0]).0
}

/// Les onglets, chacun précédé au besoin de l'étiquette de son groupe. Un groupe replié ne montre qu'elle,
/// et l'onglet affiché s'il en fait partie.
fn tab_list(tabs: &[&TabInfo], groups: &[Group], active: u32) -> String {
    let mut out = String::new();
    let mut last = 0;
    for t in tabs {
        let group = groups.iter().find(|g| g.id == t.group);
        if let Some(group) = group.filter(|_| t.group != last) {
            let count = tabs.iter().filter(|o| o.group == group.id).count();
            let name = if group.name.is_empty() { "Groupe" } else { &group.name };
            _ = write!(
                out,
                r#"<button class="etiquette" style="--groupe:{}" data-a="groupe-plie" data-d="menu-groupe" data-id="{}" aria-expanded="{}" title="Clic : plier ou déplier. Clic droit : modifier.">{}{}</button>"#,
                group_color(group),
                group.id,
                !group.folded,
                esc(name),
                if group.folded { format!(" · {count}") } else { String::new() },
            );
        }
        last = t.group;
        if group.is_none_or(|g| !g.folded || t.id == active) {
            out += &tab(t, active, group.map_or("", group_color));
        }
    }
    out
}

/// Bouton de l'espace courant ; absent tant qu'il n'y en a qu'un.
fn space_button(spaces: &[Space], current: u32) -> String {
    if spaces.is_empty() {
        return String::new();
    }
    let name = spaces.iter().find(|s| s.id == current).map_or("Principal", |s| &s.name);
    format!(
        r#"<button class="espace" data-a="menu-espaces" title="Changer d’espace de travail">{}<span class="coupe">{}</span></button>"#,
        icon("couches"),
        esc(name)
    )
}

fn window_buttons(config: &Config) -> String {
    if MAC || config.native_frame {
        return String::new();
    }
    let button = |action, name, label, class| {
        format!(r#"<button class="{class}" data-a="{action}" aria-label="{label}">{}</button>"#, icon(name))
    };
    format!(
        r#"<div class="fenetre">{}{}{}</div>"#,
        button("reduire", "min", "Réduire", ""),
        button("agrandir", "max", "Agrandir", ""),
        button("quitter", "x", "Fermer", "fermer"),
    )
}

pub fn tab_row(
    config: &Config,
    tabs: &[&TabInfo],
    active: u32,
    groups: &[Group],
    spaces: &[Space],
    space: u32,
) -> String {
    if config.side_tabs {
        return String::new();
    }
    format!(
        r#"{}<div class="onglets" role="tablist">{}</div>{}<span class="vide"></span>{}"#,
        space_button(spaces, space),
        tab_list(tabs, groups, active),
        tool("nouveau", "plus", "Nouvel onglet", true),
        window_buttons(config)
    )
}

pub fn tab_column(tabs: &[&TabInfo], active: u32, groups: &[Group], spaces: &[Space], space: u32) -> String {
    format!(
        r#"{}{}<button class="neuf" data-a="nouveau">{}Nouvel onglet</button>"#,
        space_button(spaces, space),
        tab_list(tabs, groups, active),
        icon("plus")
    )
}

/// Boutons proposés pour la barre d'outils : action, icône, libellé.
pub const TOOLS: [(&str, &str, &str); 22] = [
    ("precedent", "back", "Page précédente"),
    ("suivant", "forward", "Page suivante"),
    ("recharger", "reload", "Recharger"),
    ("accueil", "home", "Page d’accueil"),
    ("page:downloads", "down", "Téléchargements"),
    ("ambiance", "note", "Ambiance sonore"),
    ("page:passwords", "cle", "Mots de passe"),
    ("page:history", "history", "Historique"),
    ("page:bookmarks", "star", "Favoris"),
    ("page:settings", "gear", "Réglages"),
    ("prive", "mask", "Nouvel onglet privé"),
    ("clair-sombre", "lune", "Clair ou sombre"),
    ("travail", "cible", "Séance de travail"),
    ("bande-trouver", "find", "Rechercher dans la page"),
    ("dupliquer", "copie", "Dupliquer l’onglet"),
    ("onglets-cote", "module", "Onglets en haut ou sur le côté"),
    ("imprimer", "print", "Imprimer"),
    ("menu-extensions", "puzzle", "Extensions"),
    ("menu-lecteurs", "play", "Lecteurs : musique et vidéos ouvertes"),
    ("capture", "image", "Capturer la page"),
    ("menu-panneaux", "panneau", "Panneau : notes et sites épinglés"),
    ("menu", "menu", "Menu"),
];

/// Ce que la barre d'outils montre de l'état du moment.
#[derive(Default)]
pub struct Bar {
    /// Avancement moyen des téléchargements en cours.
    pub progress: Option<i32>,
    pub playing: bool,
    pub working: bool,
}

/// `before` : la partie à gauche de l'adresse, sinon celle de droite.
pub fn toolbar(config: &Config, t: &TabInfo, bar: &Bar, before: bool) -> String {
    let at = config.toolbar.iter().position(|b| b == "adresse").unwrap_or(0);
    let list = if before { &config.toolbar[..at] } else { &config.toolbar[at..] };
    let mut out = String::new();
    for id in list {
        let Some(&(action, name, label)) = TOOLS.iter().find(|b| b.0 == id) else { continue };
        out += &match action {
            "precedent" => tool(action, name, label, t.back),
            "suivant" => tool(action, name, label, t.forward),
            "recharger" if t.loading => tool("arreter", "x", "Arrêter le chargement", true),
            "ambiance" if bar.playing => {
                tool(action, name, "Arrêter l’ambiance", true).replace("class=\"ico\"", "class=\"ico vif\"")
            }
            "travail" if bar.working => {
                tool(action, name, "Séance en cours", true).replace("class=\"ico\"", "class=\"ico vif\"")
            }
            _ => tool(action, name, label, true),
        };
        if let Some(percent) = bar.progress.filter(|_| action == "page:downloads") {
            _ = write!(out, r#"<span class="pastille">{percent} %</span>"#);
        }
    }
    if !before && config.side_tabs {
        out += &window_buttons(config);
    }
    out
}

pub fn security(t: &TabInfo, blocked: u32) -> String {
    let (class, name, text) = if t.private {
        ("etat", "mask", "Privé")
    } else if t.url.starts_with("https://") {
        ("etat", "lock", "")
    } else if t.url.starts_with("http://") {
        ("etat alerte", "alert", "Non sécurisé")
    } else {
        ("etat", "search", "")
    };
    let inside = format!(r#"<span class="{class}" style="padding:0">{}{text}</span>"#, icon(name));
    if !t.url.starts_with("http") {
        return inside;
    }
    let count = if blocked > 0 { format!("<small>{blocked}</small>") } else { String::new() };
    format!(
        r#"<button class="site" data-a="menu-site" title="Ce site : protections, autorisations et règles" aria-label="Ce site">{inside}{count}</button>"#
    )
}

pub fn star(on: bool) -> String {
    let label = if on { "Retirer des favoris" } else { "Ajouter aux favoris" };
    let button = tool("favori", "star", label, true);
    if on { button.replace("class=\"ico\"", "class=\"ico plein\"") } else { button }
}

/// La barre montre les favoris sans dossier ; sans aucun, elle ne prend pas de place.
pub fn shows_marks(config: &Config, marks: &[Link]) -> bool {
    config.bookmarks_bar && marks.iter().any(|m| m.folder.is_empty())
}

pub fn bookmarks_bar(config: &Config, marks: &[Link]) -> String {
    if !shows_marks(config, marks) {
        return String::new();
    }
    marks.iter().filter(|m| m.folder.is_empty()).fold(String::new(), |mut out, link| {
        let name = if link.title.is_empty() { nav::short(&link.url) } else { &link.title };
        _ = write!(
            out,
            r#"<button data-a="ouvrir" data-m="ouvrir-fond" data-v="{url}" title="{url}">{}<span class="coupe">{}</span></button>"#,
            letter(link),
            esc(name),
            url = esc(&link.url),
        );
        out
    })
}

pub fn find_band() -> String {
    format!(
        r#"<input id="trouver" autofocus data-i="trouver" data-touches="trouver-touche" placeholder="Rechercher dans la page" aria-label="Rechercher dans la page"><span id="trouves" class="pastille"></span>{}{}<p></p>{}"#,
        tool("trouver-avant", "back", "Résultat précédent", true),
        tool("trouver-apres", "forward", "Résultat suivant", true),
        tool("bande-non", "x", "Fermer", true),
    )
}

pub fn permission_band(origin: &str, wants: &str) -> String {
    format!(
        r#"<p class="coupe"><b>{}</b> demande : {}</p><button class="btn" data-a="bande-non">Bloquer</button><button class="btn" data-a="bande-une-fois">Cette fois</button><button class="btn fort" data-a="bande-oui">Autoriser</button>"#,
        esc(nav::host(origin)),
        esc(wants),
    )
}

pub fn auth_band(host: &str) -> String {
    format!(
        r#"<p class="coupe">Connexion demandée par <b>{}</b></p><input id="auth-nom" autofocus data-i="auth-nom" placeholder="Identifiant" aria-label="Identifiant" autocomplete="off"><input type="password" data-i="auth-mdp" data-touches="auth-touche" placeholder="Mot de passe" aria-label="Mot de passe"><button class="btn" data-a="bande-non">Annuler</button><button class="btn fort" data-a="bande-oui">Se connecter</button>"#,
        esc(host),
    )
}

pub fn phase_band(phase: Phase, next: Option<Phase>) -> String {
    let buttons = match next {
        Some(next) => format!(
            r#"<button class="btn" data-a="bande-non">Plus tard</button><button class="btn fort" data-a="bande-oui">Commencer : {}</button>"#,
            next.name()
        ),
        None => r#"<button class="btn fort" data-a="bande-non">OK</button>"#.into(),
    };
    format!(r#"<p class="coupe"><b>{}</b> : terminé.</p>{buttons}"#, phase.name())
}

pub fn engine_band(text: &str) -> String {
    format!(
        r#"<p title="{0}"><b>Sécurité</b> : {0}</p><button class="btn" data-a="bande-non">Me le rappeler dans une semaine</button><button class="btn fort" data-a="bande-oui">En savoir plus</button>"#,
        esc(text)
    )
}

pub fn suggestions(items: &[Suggestion], selected: Option<usize>) -> String {
    items.iter().enumerate().fold(String::new(), |mut out, (n, s)| {
        let class = if selected == Some(n) { "ligne actif" } else { "ligne" };
        let address = match s.kind {
            _ if !s.act.is_empty() => esc(&s.url),
            "search" | "url" | "web" => String::new(),
            _ => esc(nav::short(&s.url)),
        };
        _ = write!(
            out,
            r#"<button id="s{n}" class="{class}" data-a="suggestion" data-v="{n}">{}<span class="titre coupe">{}</span><span class="adresse coupe">{address}</span></button>"#,
            icon(s.kind),
            esc(&s.title),
        );
        out
    })
}

/// Contenu d'un menu et sa hauteur.
#[derive(Default)]
pub struct Menu {
    pub html: String,
    pub height: i32,
}

impl Menu {
    fn new() -> Self {
        Self { html: String::new(), height: 12 }
    }

    fn sep(&mut self) {
        self.html += r#"<div class="sep"></div>"#;
        self.height += 11;
    }

    /// `extra` : attributs de la ligne, déjà échappés.
    fn row(&mut self, action: &str, image: &str, label: &str, extra: &str, keys: &str) {
        _ = write!(
            self.html,
            r#"<button class="ligne" data-a="{action}" {extra}>{}<span class="coupe">{}</span><kbd>{keys}</kbd></button>"#,
            icon(image),
            esc(label),
        );
        self.height += ROW_H;
    }

    fn field(&mut self, input: &str, id: u32, value: &str, hint: &str) {
        _ = write!(
            self.html,
            r#"<input class="champ" data-i="{input}" data-id="{id}" data-touches="menu-touche" value="{}" placeholder="{hint}" aria-label="{hint}" maxlength="40" autocomplete="off">"#,
            esc(value)
        );
        self.height += 42;
    }
}

/// Panneau du cadenas : ce que Ferrox sait du site affiché, et ses règles.
pub fn site_menu(t: &TabInfo, config: &Config, blocked: &Counts) -> Menu {
    let mut menu = Menu::new();
    let site = shield::site(&t.url);
    let rule = config.rules.get(site).cloned().unwrap_or_default();
    let mut text = |line: String| {
        _ = write!(menu.html, r#"<p class="ligne-texte coupe">{line}</p>"#);
        menu.height += 26;
    };
    text(format!("<b>{}</b>", esc(site)));
    text(
        if t.url.starts_with("https://") {
            "Connexion chiffrée."
        } else {
            "Connexion non chiffrée : tout peut être lu en chemin."
        }
        .into(),
    );
    let total: u32 = blocked.values().sum();
    text(match (config.block_trackers, rule.free, total) {
        (false, ..) => "Le blocage des traqueurs est coupé.".into(),
        (_, true, _) => "Rien n’est bloqué ici, à votre demande.".into(),
        (_, _, 0) => "Aucun traqueur connu sur cette page.".into(),
        _ => format!("{total} requêtes de traqueurs bloquées :"),
    });
    let mut list: Vec<(&String, &u32)> = blocked.iter().collect();
    list.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
    for (domain, count) in list.iter().take(6) {
        text(format!(r#"<span class="retrait">{}</span> <small>{count}</small>"#, esc(domain)));
    }
    if list.len() > 6 {
        text(format!(r#"<span class="retrait">et {} autres</span>"#, list.len() - 6));
    }
    menu.sep();
    if config.block_trackers {
        let label = if rule.free { "Bloquer de nouveau les traqueurs ici" } else { "Ne rien bloquer sur ce site" };
        menu.row("site-regle", "bouclier", label, r#"data-v="libre""#, "");
    }
    if !t.private {
        let (label, image) =
            if rule.mute { ("Rendre le son à ce site", "son") } else { ("Toujours muet sur ce site", "muet") };
        menu.row("site-regle", image, label, r#"data-v="muet""#, "");
        let label = if rule.awake { "Permettre sa mise en veille" } else { "Ne jamais le mettre en veille" };
        menu.row("site-regle", "lune", label, r#"data-v="eveil""#, "");
        let label = if rule.folder.is_empty() {
            "Dossier de ses téléchargements…"
        } else {
            "Ne plus ranger ses fichiers à part"
        };
        menu.row("site-dossier", "down", label, "", "");
        let origins = ["https://", "https://www.", "http://", "http://www."].map(|p| format!("{p}{site}"));
        for (origin, answers) in origins.iter().filter_map(|o| Some((o, config.sites.get(o)?))) {
            for (name, yes) in answers {
                let label = format!("{} : {name}. Oublier", if *yes { "Autorisé" } else { "Refusé" });
                menu.row("site-oubli", "x", &label, &format!(r#"data-v="{}""#, esc(origin)), "");
            }
        }
    }
    menu.sep();
    menu.row("site-effacer", "poubelle", "Effacer ses cookies et ses données", "", "");
    menu
}

/// `closed` : un onglet fermé peut être rouvert.
pub fn menu(config: &Config, closed: bool) -> Menu {
    let mut menu = Menu::new();
    for (action, name, label) in [
        ("nouveau", "plus", "Nouvel onglet"),
        ("prive", "mask", "Nouvel onglet privé"),
        ("rouvrir", "history", "Rouvrir l’onglet fermé"),
        ("menu-espaces", "couches", "Espaces de travail…"),
        ("menu-panneaux", "panneau", "Panneau latéral…"),
        ("menu-extensions", "puzzle", "Extensions…"),
        ("menu-profils", "profil", "Profils…"),
        ("", "", ""),
        ("page:history", "history", "Historique"),
        ("page:bookmarks", "star", "Favoris"),
        ("page:downloads", "down", "Téléchargements"),
        ("page:passwords", "cle", "Mots de passe"),
        ("", "", ""),
        ("bande-trouver", "find", "Rechercher dans la page"),
        ("capture", "image", "Capturer ce qui est affiché"),
        ("capture-page", "image", "Capturer toute la page"),
        ("menu-lecteurs", "play", "Lecteurs ouverts…"),
        ("imprimer", "print", "Imprimer"),
        ("zoom-plus", "zoom", "Agrandir la page"),
        ("zoom-moins", "zoom", "Réduire la page"),
        ("outils-dev", "code", "Outils de développement"),
        ("", "", ""),
        ("page:settings", "gear", "Réglages et thèmes"),
        ("quitter", "exit", "Quitter"),
    ] {
        if action.is_empty() {
            menu.sep();
        } else {
            let off = if action == "rouvrir" && !closed { "disabled" } else { "" };
            menu.row(action, name, label, off, &keys::label(config, action));
        }
    }
    menu
}

/// Menu d'un onglet (clic droit).
pub fn tab_menu(t: &TabInfo, groups: &[Group], spaces: &[Space]) -> Menu {
    let mut menu = Menu::new();
    let id = format!(r#"data-id="{}""#, t.id);
    menu.row("onglet-epingle", "epingle", if t.pinned { "Détacher" } else { "Épingler" }, &id, "");
    menu.row("onglet-double", "copie", "Dupliquer", &id, "");
    menu.row(
        "onglet-muet",
        if t.muted { "son" } else { "muet" },
        if t.muted { "Rendre le son" } else { "Couper le son" },
        &id,
        "",
    );
    menu.row("onglet-veille", "lune", "Mettre en veille", &id, "");
    if !t.private {
        let label = if t.brief { "Garder cet onglet" } else { "Rendre temporaire" };
        menu.row("onglet-bref", "sablier", label, &id, "");
    }
    menu.sep();
    let mut to = |action: &str, image: &str, label: &str, target: u32| {
        menu.row(action, image, label, &format!(r#"{id} data-v="{target}""#), "");
    };
    if t.group != 0 {
        to("onglet-groupe", "x", "Retirer du groupe", 0);
    }
    for group in groups.iter().filter(|g| g.id != t.group).take(6) {
        to(
            "onglet-groupe",
            "module",
            &format!("Vers « {} »", if group.name.is_empty() { "Groupe" } else { &group.name }),
            group.id,
        );
    }
    menu.row("onglet-groupe-neuf", "plus", "Nouveau groupe", &id, "");
    if !spaces.is_empty() {
        menu.sep();
        for (space, name) in space_names(spaces).filter(|s| s.0 != t.space).take(6) {
            menu.row(
                "onglet-espace",
                "couches",
                &format!("Vers l’espace « {name} »"),
                &format!(r#"{id} data-v="{space}""#),
                "",
            );
        }
    }
    menu.sep();
    menu.row("onglet-autres", "x", "Fermer les autres onglets", &id, "");
    menu.row("fermer", "x", "Fermer", &id, "");
    menu
}

pub fn group_menu(group: &Group) -> Menu {
    let mut menu = Menu::new();
    menu.field("groupe-nom", group.id, &group.name, "Nom du groupe");
    menu.html += r#"<div class="accents petits">"#;
    for (color, name) in GROUP_COLORS {
        _ = write!(
            menu.html,
            r#"<button data-a="groupe-couleur" data-id="{}" data-v="{color}" style="background:{color}" aria-label="{name}" aria-pressed="{}"></button>"#,
            group.id,
            group.color == color
        );
    }
    menu.html += "</div>";
    menu.height += 40;
    let id = format!(r#"data-id="{}""#, group.id);
    menu.row("groupe-defaire", "module", "Dégrouper", &id, "");
    menu.row("groupe-fermer", "x", "Fermer le groupe", &id, "");
    menu
}

/// Comptes d'un même site, au choix.
pub fn login_menu(list: &[Login]) -> String {
    let mut menu = Menu::new();
    for login in list.iter().take(12) {
        menu.row("remplir-compte", "cle", &login.user, &format!(r#"data-id="{}""#, login.id), "");
    }
    menu.html
}

pub fn space_names(spaces: &[Space]) -> impl Iterator<Item = (u32, &str)> {
    std::iter::once((0, "Principal")).chain(spaces.iter().map(|s| (s.id, s.name.as_str())))
}

pub fn space_menu(spaces: &[Space], current: u32) -> Menu {
    let mut menu = Menu::new();
    for (id, name) in space_names(spaces) {
        menu.row("espace", if id == current { "coche" } else { "couches" }, name, &format!(r#"data-id="{id}""#), "");
    }
    menu.sep();
    if let Some(space) = spaces.iter().find(|s| s.id == current) {
        menu.field("espace-nom", space.id, &space.name, "Nom de l’espace");
        menu.row(
            "espace-moins",
            "x",
            "Supprimer cet espace, garder ses onglets",
            &format!(r#"data-id="{}""#, space.id),
            "",
        );
    }
    menu.row("espace-plus", "plus", "Nouvel espace", "", "");
    menu.row("sessions-plus", "copie", "Enregistrer ces onglets comme session", "", "");
    menu
}

/// `shown` : page du panneau ouvert ; `here` : adresse de l'onglet affiché.
pub fn panel_menu(panels: &[Link], shown: Option<&str>, here: &str) -> Menu {
    let mut menu = Menu::new();
    let notes = Link { url: NOTES.into(), title: "Notes".into(), ..Link::default() };
    for panel in std::iter::once(&notes).chain(panels) {
        let image = match shown == Some(&panel.url) {
            true => "coche",
            false if panel.url == NOTES => "note-page",
            false => "url",
        };
        let label = if panel.title.is_empty() { nav::short(&panel.url) } else { &panel.title };
        menu.row("panneau", image, label, &format!(r#"data-v="{}""#, esc(&panel.url)), "");
    }
    menu.sep();
    if here.starts_with("http") && !panels.iter().any(|p| p.url == here) {
        menu.row("panneau-plus", "epingle", "Épingler la page affichée ici", "", "");
    }
    if let Some(url) = shown {
        menu.row("panneau-fermer", "x", "Fermer ce panneau et l’arrêter", "", "");
        if url != NOTES {
            menu.row("panneau-onglet", "tab", "En faire un onglet", "", "");
            menu.row("panneau-moins", "poubelle", "Retirer de cette liste", "", "");
        }
    }
    menu
}

/// Lecteur trouvé dans une page. Tout y vient du site.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct Player {
    #[serde(skip)]
    pub id: u32,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub time: f64,
    pub total: f64,
    pub video: bool,
}

pub fn player_menu(players: &[Player]) -> Menu {
    let mut menu = Menu::new();
    let clock = |t: f64| format!("{}:{:02}", t as u64 / 60, t as u64 % 60);
    for player in players {
        let id = format!(r#"data-id="{}""#, player.id);
        let label = if player.artist.is_empty() {
            player.title.clone()
        } else {
            format!("{}, {}", player.title, player.artist)
        };
        let time = if player.total > 0.0 {
            format!("{} / {}", clock(player.time), clock(player.total))
        } else {
            String::new()
        };
        menu.row("lecteur-jouer", if player.playing { "pause" } else { "play" }, &label, &id, &time);
        if player.video {
            menu.row("lecteur-image", "max", "Petite fenêtre au-dessus des autres", &id, "");
        }
        menu.row("lecteur-voir", "tab", "Aller à cette page", &id, "");
        menu.sep();
    }
    if players.is_empty() {
        menu.row("", "note", "Rien à écouter ni à regarder", "disabled", "");
    }
    menu
}

/// Extensions en marche : leur fenêtre s'ouvre dans le panneau, leurs options dans un onglet.
pub fn extension_menu(extensions: &[Extension], shown: Option<&str>) -> Menu {
    let mut menu = Menu::new();
    for extension in extensions {
        let popup = extension.url(&extension.popup);
        let image = if shown == Some(&popup) { "coche" } else { "puzzle" };
        let page = |url: &str| format!(r#"data-v="{}""#, esc(url));
        if extension.popup.is_empty() {
            menu.row("panneau", image, &extension.name, "disabled", "");
        } else {
            menu.row("panneau", image, &extension.name, &page(&popup), "");
        }
        if !extension.options.is_empty() {
            let label = format!("{} : options", extension.name);
            menu.row("ouvrir-onglet", "gear", &label, &page(&extension.url(&extension.options)), "");
        }
    }
    if extensions.is_empty() {
        menu.row("", "puzzle", "Aucune extension en marche", "disabled", "");
    }
    menu.sep();
    if shown.is_some_and(|url| url.starts_with("chrome-extension:")) {
        menu.row("panneau-fermer", "x", "Fermer ce panneau et l’arrêter", "", "");
    }
    menu.row("extensions-gerer", "gear", "Gérer les extensions", "", "");
    menu
}

pub const NOTES: &str = "ferrox://notes/";

pub fn notes(text: &str) -> String {
    format!(
        r#"<div class="bloc-notes"><h1>Notes</h1><textarea id="notes" class="champ" data-i="notes" aria-label="Notes" placeholder="Écrivez ici. Tout est gardé sur cet ordinateur." maxlength="20000">{}</textarea><div class="actions"><button class="btn" data-a="note-page">Noter la page affichée</button></div></div>"#,
        esc(text)
    )
}

pub fn profile_menu(profiles: &[Profile], current: u32) -> Menu {
    let mut menu = Menu::new();
    for profile in profiles {
        let image = if profile.id == current { "coche" } else { "profil" };
        let more = if profile.open && profile.id != current { "ouvert" } else { "" };
        menu.row("profil", image, &profile.name, &format!(r#"data-id="{}""#, profile.id), more);
    }
    menu.sep();
    menu.row("profil-plus", "plus", "Nouveau profil", "", "");
    menu.row("profil-gerer", "gear", "Gérer les profils", "", "");
    menu
}

// ---------------------------------------------------------------- pages internes

/// `plain` : le site n'a peut-être pas de version chiffrée, proposer l'autre.
pub fn error(url: &str, reason: &str, plain: bool) -> String {
    let more = if plain {
        r#" <button class="btn" data-a="sans-chiffrement">Continuer sans chiffrement</button><p style="margin-top:16px">Sans chiffrement, le réseau que vous utilisez peut lire et modifier cette page.</p>"#
    } else {
        ""
    };
    format!(
        r#"<h1>Impossible d’ouvrir cette page</h1><p style="user-select:text">{}</p><p style="margin:14px 0 24px">Vérifiez l’adresse et votre connexion, puis réessayez.<br>Détail technique : {}</p><button class="btn fort" data-a="reessayer">Réessayer</button>{more}"#,
        esc(url),
        esc(reason),
    )
}

pub const BRAND: &str =
    concat!(r#"<header class="marque"><b>Ferrox</b><span>v"#, env!("CARGO_PKG_VERSION"), "</span></header>");

/// En-tête commun : nom, puis pages internes en onglets. Le titre reste pour les lecteurs d'écran.
pub fn page_head(here: &str) -> String {
    let title = PAGES.iter().find(|p| p.0 == here).map_or("", |p| p.1);
    let links: String = PAGES[1..7]
        .iter()
        .map(|(id, name)| {
            let class = if *id == here { r#" class="ici" aria-current="page""# } else { "" };
            format!(r#"<button data-a="ici:{id}"{class}>{name}</button>"#)
        })
        .collect();
    format!(r#"{BRAND}<nav>{links}</nav><h1 class="lu">{title}</h1>"#)
}

/// Message qui passe ; `button` : action, attributs déjà échappés et libellé.
pub fn toast(image: &str, text: &str, button: Option<(&str, &str, &str)>) -> String {
    let button = button.map(|(action, extra, label)| {
        format!(r#"<button class="btn" data-a="{action}" {extra}>{}</button>"#, esc(label))
    });
    format!(
        r#"<div class="toast" role="status">{}<p>{}</p>{}<button class="ico" data-a="menu-fermer" aria-label="Fermer">{}</button></div>"#,
        icon(image),
        esc(text),
        button.unwrap_or_default(),
        icon("x")
    )
}

/// `when` : horodatage Unix, que la page affiche à l'heure locale et regroupe par jour.
fn row(link: &Link, when: Option<u64>, remove: &str) -> String {
    let title = if link.title.is_empty() { nav::short(&link.url) } else { &link.title };
    let when = when.map(|w| format!(r#"<time data-t="{w}"></time>"#)).unwrap_or_default();
    format!(
        r#"<div class="element"><button class="lien" data-a="ouvrir-ici" data-m="ouvrir-fond" data-v="{url}"><span class="titre coupe">{}</span><span class="adresse coupe">{}</span></button>{when}<button class="ico" data-a="{remove}" data-v="{url}" aria-label="Supprimer" title="Supprimer">{}</button></div>"#,
        esc(title),
        esc(nav::short(&link.url)),
        icon("x"),
        url = esc(&link.url),
    )
}

pub fn history(store: &Store) -> String {
    let mut closed = String::new();
    for (n, tab) in store.session.closed.iter().enumerate().rev() {
        _ = write!(
            closed,
            r#"<div class="element"><button class="lien" data-a="ferme-rouvrir" data-id="{n}"><span class="titre coupe">{}</span><span class="adresse coupe">{}</span></button><time data-t="{}"></time></div>"#,
            esc(if tab.title.is_empty() { nav::short(&tab.url) } else { &tab.title }),
            esc(nav::short(&tab.url)),
            tab.when
        );
    }
    if !closed.is_empty() {
        let count = store.session.closed.len();
        closed = format!(
            r#"<details class="fermes" id="fermes"><summary>Onglets fermés · {count}</summary><div class="liste">{closed}</div></details>"#
        );
    }
    let mut kept = String::new();
    for k in store.session.kept.iter().rev() {
        _ = write!(
            kept,
            r#"<div class="profil"><input class="champ" data-c="sessions-nom" data-id="{0}" value="{1}" maxlength="40" aria-label="Nom de la session"><small>{2} onglets</small><button class="btn" data-a="sessions-ouvrir" data-id="{0}">Ouvrir</button><button class="btn" data-a="sessions-moins" data-id="{0}" data-sur="Oublier ?">Retirer</button></div>"#,
            k.id,
            esc(&k.name),
            k.tabs.len()
        );
    }
    if !kept.is_empty() {
        let count = store.session.kept.len();
        kept = format!(
            r#"<details class="fermes" id="sessions"><summary>Sessions enregistrées · {count}</summary>{kept}</details>"#
        );
    }
    format!(
        r#"{}{kept}{closed}<div class="actions"><input class="champ" data-i="hist-cherche" placeholder="Rechercher dans l’historique" aria-label="Rechercher dans l’historique"><span id="vider"><button class="btn" data-a="hist-vider">Effacer l’historique et les cookies</button></span></div><div id="liste" class="liste">{}</div>"#,
        page_head("history"),
        history_list(store, "", HISTORY_STEP)
    )
}

pub const HISTORY_STEP: usize = 300;

pub fn history_list(store: &Store, filter: &str, limit: usize) -> String {
    let filter = filter.to_lowercase();
    let mut items: Vec<_> = store
        .history
        .iter()
        .filter(|(url, v)| url.to_lowercase().contains(&filter) || v.title.to_lowercase().contains(&filter))
        .collect();
    items.sort_by_key(|(_, v)| std::cmp::Reverse(v.last));
    if items.is_empty() {
        return "<p>Aucune page trouvée.</p>".into();
    }
    let rows = items.iter().take(limit).map(|(url, v)| {
        row(&Link { url: (*url).clone(), title: v.title.clone(), ..Link::default() }, Some(v.last), "hist-suppr")
    });
    let mut out: String = rows.collect();
    if items.len() > limit {
        let left = items.len() - limit;
        _ = write!(out, r#"<button class="btn large" data-a="hist-plus">Afficher plus ({left} restantes)</button>"#);
    }
    out
}

pub fn bookmarks(store: &Store) -> String {
    let mut marks: Vec<&Link> = store.bookmarks.iter().collect();
    marks.sort_by_key(|b| b.folder.to_lowercase());
    let mut list = String::new();
    for group in marks.chunk_by(|a, b| a.folder == b.folder) {
        if !group[0].folder.is_empty() {
            _ = write!(list, "<h2>{}</h2>", esc(&group[0].folder));
        }
        list.extend(group.iter().map(|b| row(b, None, "fav-suppr")));
    }
    let empty = "<p>Aucun favori. Cliquez sur l’étoile dans la barre d’adresse pour garder une page.</p>";
    format!(r#"{}<div class="liste">{}</div>"#, page_head("bookmarks"), if list.is_empty() { empty } else { &list })
}

pub fn size(bytes: i64) -> String {
    match bytes as f64 {
        b if b >= 1e9 => format!("{:.2} Go", b / 1e9),
        b if b >= 1e6 => format!("{:.1} Mo", b / 1e6),
        b => format!("{:.0} Ko", (b / 1e3).ceil()),
    }
    .replace('.', ",")
}

/// Page servie à la place d'un site fermé pendant une séance de travail.
pub fn focus_page(url: &str, left: u64) -> String {
    format!(
        r#"<div class="centre"><h1>Séance de travail en cours</h1><p>{} est fermé jusqu’à la fin de la séance, dans {} min.</p><div class="actions"><button class="btn fort" data-a="precedent">Revenir</button><button class="btn" data-a="concentration-pause">Ouvrir quand même, 5 minutes</button></div></div>"#,
        esc(nav::host(url)),
        left.div_ceil(60).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::{DlState, Download};

    use std::slice::from_ref;

    const EVIL: &str = r#"<img src=x onerror="alert(1)">'&"#;

    fn evil_extension() -> Extension {
        let evil = || EVIL.to_owned();
        Extension {
            dir: evil(),
            id: evil(),
            name: evil(),
            version: evil(),
            about: evil(),
            wants: vec![evil()],
            popup: evil(),
            options: evil(),
        }
    }

    #[test]
    fn web_text_is_always_escaped() {
        let tab = TabInfo { id: 1, url: EVIL.into(), title: EVIL.into(), icon: EVIL.into(), ..Default::default() };
        let mut store = Store::load(std::path::Path::new("/inexistant"));
        store.visit(EVIL);
        store.toggle_bookmark(EVIL, EVIL);
        store.config.css = "</style><script>".into();
        store.config.shortcuts = vec![Link { url: EVIL.into(), title: EVIL.into(), folder: String::new() }];
        store.config.font = "x;}</style>".into();
        let download = Download { id: 1, path: EVIL.into(), error: EVIL.into(), ..Download::default() };
        let old =
            crate::store::Fetched { url: EVIL.into(), path: EVIL.into(), error: EVIL.into(), ..Default::default() };
        store.session.closed.push(crate::store::Closed { url: EVIL.into(), title: EVIL.into(), ..Default::default() });
        let group = Group { id: 1, name: EVIL.into(), color: EVIL.into(), folded: false };
        let space = Space { id: 1, name: EVIL.into() };
        let login = Login { id: 1, site: EVIL.into(), user: EVIL.into(), password: EVIL.into(), ..Login::default() };
        store.config.walls =
            vec![crate::store::Wall { id: "1".into(), name: EVIL.into(), album: EVIL.into(), ..Default::default() }];
        store.config.rules = [(EVIL.into(), shield::Rule { folder: EVIL.into(), ..Default::default() })].into();
        store.config.list_url = EVIL.into();
        store.session.kept.push(crate::store::Kept { name: EVIL.into(), ..Default::default() });
        store.shield.entry(0).or_default().insert(EVIL.into(), 3);
        store.config.sites = [(EVIL.into(), [(EVIL.into(), true)].into())].into();
        store.config.widgets = crate::widgets::KINDS
            .iter()
            .map(|k| {
                crate::widgets::add(&mut store.config.clone(), k.id)
                    .map(|_| {
                        let mut config = Config { widgets: Vec::new(), ..Config::default() };
                        crate::widgets::add(&mut config, k.id);
                        config.widgets.remove(0)
                    })
                    .unwrap()
            })
            .collect();
        store.focus.add_task(EVIL);
        store.focus.notes = EVIL.into();
        store.focus.add_event("2026-01-01", EVIL);
        store.time.entry(0).or_default().insert(EVIL.into(), 3);
        let feed =
            crate::rss::Feed { title: EVIL.into(), items: vec![(EVIL.into(), EVIL.into())], error: String::new() };
        let live = crate::widgets::Live {
            feeds: [(EVIL.to_owned(), feed)].into(),
            downloads: vec![(EVIL.into(), 3)],
            ..Default::default()
        };
        let tab = TabInfo { group: 1, ..tab };
        let facts = crate::settings::Facts {
            editing: "+".into(),
            engine: EVIL.into(),
            profiles: vec![Profile { id: 1, name: EVIL.into(), open: false }],
            profile_said: EVIL.into(),
            list_said: EVIL.into(),
            ..Default::default()
        };
        let html = [
            tab_row(&store.config, &[&tab], 1, from_ref(&group), from_ref(&space), 1),
            tab_column(&[&tab], 1, from_ref(&group), from_ref(&space), 1),
            tab_menu(&tab, &[Group { id: 2, ..group.clone() }], from_ref(&space)).html,
            group_menu(&group).html,
            space_menu(&[space], 1).html,
            login_menu(&[login]),
            bookmarks_bar(&store.config, &store.bookmarks),
            suggestions(&nav::suggest(&store, EVIL, from_ref(&tab), &[(1, EVIL.into())]), None),
            suggestions(
                &nav::suggest(&store, &format!("> {}", &EVIL[1..4]), from_ref(&tab), &[(1, EVIL.into())]),
                None,
            ),
            engine_band(EVIL),
            site_menu(
                &TabInfo { url: format!("https://{EVIL}"), ..TabInfo::default() },
                &store.config,
                &[(EVIL.to_owned(), 2)].into(),
            )
            .html,
            panel_menu(&[Link { url: EVIL.into(), title: EVIL.into(), ..Link::default() }], Some(EVIL), EVIL).html,
            notes(EVIL),
            player_menu(&[Player { title: EVIL.into(), artist: EVIL.into(), video: true, ..Player::default() }]).html,
            extension_menu(&[evil_extension()], None).html,
            profile_menu(&[Profile { id: 1, name: EVIL.into(), open: true }], 0).html,
            permission_band(EVIL, EVIL),
            auth_band(EVIL),
            crate::widgets::page(&store, &live, false),
            crate::widgets::page(&store, &Default::default(), false),
            error(EVIL, EVIL, true),
            focus_page(EVIL, 1),
            history(&store),
            bookmarks(&store),
            crate::downloads::page(
                &[download.clone(), Download { state: DlState::Failed, private: true, ..download }],
                &[old.clone(), crate::store::Fetched { failed: true, ..old }],
                EVIL,
                &("autres".into(), EVIL.to_lowercase()),
            ),
            toast("info", EVIL, Some(("x", "", "y"))),
            crate::settings::settings(&store, &facts),
            crate::settings::panel(&store.config),
            crate::settings::welcome(&store, &facts),
            css(&store.config, true),
        ]
        .concat();
        assert!(!html.contains("<img src=x") && !html.contains("</style>") && !html.contains(r#"onerror=""#));
    }

    #[test]
    fn dates_and_sizes() {
        assert_eq!((size(1_500_000), size(2_340_000_000)), ("1,5 Mo".into(), "2,34 Go".into()));
    }

    #[test]
    fn unknown_page_has_no_shell() {
        assert!(shell("settings", "", "", "", "", "fr").is_some() && shell("autre", "", "", "", "", "fr").is_none());
    }
}
