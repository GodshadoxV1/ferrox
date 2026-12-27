//! Rendu HTML de l'interface. Aucune dépendance à CEF : des données en entrée, du texte en sortie.
//! Tout texte venant du web (titres, adresses) passe par [`esc`].

use crate::{
    import::Source,
    modules::{self, MODULES},
    nav::{self, Suggestion},
    store::{Config, Link, Store, Theme, luminance},
};
use std::{fmt::Write, path::PathBuf};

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

fn icon(name: &str) -> String {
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
        "max" => "M3.500 3.500h9v9h-9z",
        _ => "",
    };
    format!(r#"<svg viewBox="0 0 16 16" aria-hidden="true"><path d="{path}"/></svg>"#)
}

/// Bouton-icône avec libellé accessible.
fn tool(action: &str, name: &str, label: &str, enabled: bool) -> String {
    let disabled = if enabled { "" } else { " disabled" };
    let icon = icon(name);
    format!(r#"<button class="ico" data-a="{action}" title="{label}" aria-label="{label}"{disabled}>{icon}</button>"#)
}

fn letter(link: &Link) -> String {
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
         --voile:{}%;--fond:{};--film:{};color-scheme:{}}}\n{}",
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
        // Une vidéo passe par <video>, pas par le fond CSS.
        if config.wallpaper_video { "none".into() } else { format!("url('/fond?{}')", config.wallpaper_version) },
        config.wallpaper_version,
        if t.is_dark() { "dark" } else { "light" },
        if custom { config.css.replace("</", "<\\/") } else { String::new() },
    )
}

pub fn classes(config: &Config, view: &str) -> String {
    let mut out = format!("style-{} mod-{}", esc(&config.tab_style), modules::current(config).id);
    for (on, class) in [
        (MAC && !config.native_frame, " mac"),
        (config.side_tabs, " vertical"),
        (config.wallpaper, " fond"),
        (config.wallpaper && config.wallpaper_video, " film"),
        (!["haut", "cote", "pop", "newtab"].contains(&view), " page"),
    ] {
        if on {
            out += class;
        }
    }
    out
}

pub const PAGES: [(&str, &str); 6] = [
    ("newtab", "Nouvel onglet"),
    ("settings", "Réglages"),
    ("history", "Historique"),
    ("bookmarks", "Favoris"),
    ("downloads", "Téléchargements"),
    ("error", "Page indisponible"),
];

/// Document complet d'une vue ; son contenu arrive ensuite, poussé par l'application.
pub fn shell(view: &str, css: &str, classes: &str, token: &str, nonce: &str) -> Option<String> {
    let body = match view {
        "haut" => concat!(
            r#"<div id="rangee" class="rangee"></div><div class="barre"><div id="nav" class="groupe"></div>"#,
            r#"<div class="omni"><span id="etat" class="etat"></span><input id="url" data-i="omni" data-touches="omni-touche" "#,
            r#"spellcheck="false" autocomplete="off" placeholder="Rechercher ou saisir une adresse" aria-label="Adresse">"#,
            r#"<span id="etoile" class="groupe"></span></div><div id="outils" class="groupe"></div></div>"#,
            r#"<div id="favoris" class="favoris"></div><div id="bandeau" class="bandeau"></div>"#
        ),
        "cote" => r#"<div id="colonne" class="colonne"></div>"#,
        "pop" => r#"<div id="pop"></div>"#,
        "newtab" => concat!(
            r#"<div id="film"></div><main id="contenu" class="accueil"></main>"#,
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
    Some(format!(
        r#"<!doctype html><html lang="fr" class="{classes}" data-vue="{view}" data-jeton="{token}"><head><meta charset="utf-8"><title>{title}</title><style>{}{}</style><style id="theme">{css}</style></head><body>{body}<script nonce="{nonce}">{}</script></body></html>"#,
        include_str!("../assets/style.css"),
        include_str!("../assets/modules.css"),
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
}

impl TabInfo {
    pub fn label(&self) -> &str {
        match (self.title.is_empty(), nav::short(&self.url)) {
            (false, _) => &self.title,
            (true, "") => "Nouvel onglet",
            (true, url) => url,
        }
    }

    /// Adresse affichée : vide pour la page d'accueil.
    pub fn shown_url(&self) -> &str {
        if self.url.starts_with("ferrox://newtab") { "" } else { &self.url }
    }
}

fn tab(t: &TabInfo, active: u32) -> String {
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
    format!(
        r#"<div class="onglet{}{}" role="tab" aria-selected="{}" tabindex="0" draggable="true" data-glisse data-a="onglet" data-m="fermer" data-id="{id}" title="{label}">{mark}<span class="titre coupe">{label}</span><button class="x" data-a="fermer" data-id="{id}" aria-label="Fermer l’onglet">{}</button></div>"#,
        if t.id == active { " actif" } else { "" },
        if t.asleep { " dort" } else { "" },
        t.id == active,
        icon("x"),
        id = t.id,
        label = esc(t.label()),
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

pub fn tab_row(config: &Config, tabs: &[&TabInfo], active: u32) -> String {
    if config.side_tabs {
        return String::new();
    }
    let list: String = tabs.iter().map(|t| tab(t, active)).collect();
    format!(
        r#"<div class="onglets" role="tablist">{list}</div>{}<span class="vide"></span>{}"#,
        tool("nouveau", "plus", "Nouvel onglet", true),
        window_buttons(config)
    )
}

pub fn tab_column(tabs: &[&TabInfo], active: u32) -> String {
    let list: String = tabs.iter().map(|t| tab(t, active)).collect();
    format!(r#"{list}<button class="neuf" data-a="nouveau">{}Nouvel onglet</button>"#, icon("plus"))
}

pub fn nav_buttons(config: &Config, t: &TabInfo) -> String {
    let mut out = tool("precedent", "back", "Page précédente", t.back);
    out += &tool("suivant", "forward", "Page suivante", t.forward);
    out += &if t.loading {
        tool("arreter", "x", "Arrêter le chargement", true)
    } else {
        tool("recharger", "reload", "Recharger", true)
    };
    if config.home_button {
        out += &tool("accueil", "home", "Page d’accueil", true);
    }
    out
}

pub fn security(t: &TabInfo) -> String {
    let (class, name, text) = if t.private {
        ("etat", "mask", "Privé")
    } else if t.url.starts_with("https://") {
        ("etat", "lock", "")
    } else if t.url.starts_with("http://") {
        ("etat alerte", "alert", "Non sécurisé")
    } else {
        ("etat", "search", "")
    };
    format!(r#"<span class="{class}" style="padding:0">{}{text}</span>"#, icon(name))
}

pub fn star(on: bool) -> String {
    let label = if on { "Retirer des favoris" } else { "Ajouter aux favoris" };
    let button = tool("favori", "star", label, true);
    if on { button.replace("class=\"ico\"", "class=\"ico plein\"") } else { button }
}

pub fn tools(config: &Config, progress: Option<i32>) -> String {
    let mut out = String::new();
    if let Some(percent) = progress {
        out += &tool("page:downloads", "down", "Téléchargements", true);
        if percent < 100 {
            _ = write!(out, r#"<span class="pastille">{percent} %</span>"#);
        }
    }
    out += &tool("page:history", "history", "Historique", true);
    out += &tool("menu", "menu", "Menu", true);
    if config.side_tabs {
        out += &window_buttons(config);
    }
    out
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
        r#"<p class="coupe"><b>{}</b> demande : {}</p><button class="btn" data-a="bande-non">Bloquer</button><button class="btn fort" data-a="bande-oui">Autoriser</button>"#,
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

pub fn suggestions(items: &[Suggestion], selected: Option<usize>) -> String {
    items.iter().enumerate().fold(String::new(), |mut out, (n, s)| {
        let class = if selected == Some(n) { "ligne actif" } else { "ligne" };
        let address = if ["search", "url", "web"].contains(&s.kind) { String::new() } else { esc(nav::short(&s.url)) };
        _ = write!(
            out,
            r#"<button id="s{n}" class="{class}" data-a="suggestion" data-v="{n}">{}<span class="titre coupe">{}</span><span class="adresse coupe">{address}</span></button>"#,
            icon(s.kind),
            esc(&s.title),
        );
        out
    })
}

/// `closed` : un onglet fermé peut être rouvert.
pub fn menu(closed: bool) -> (String, i32) {
    let key = |keys: &str| if MAC { keys.replace("Ctrl+", "⌘").replace("Maj+", "⇧") } else { keys.into() };
    let mut height = 12;
    let mut out = String::new();
    for (action, name, label, keys) in [
        ("nouveau", "plus", "Nouvel onglet", "Ctrl+T"),
        ("prive", "mask", "Nouvel onglet privé", "Ctrl+Maj+N"),
        ("rouvrir", "history", "Rouvrir l’onglet fermé", "Ctrl+Maj+T"),
        ("", "", "", ""),
        ("page:history", "history", "Historique", "Ctrl+H"),
        ("page:bookmarks", "star", "Favoris", "Ctrl+Maj+O"),
        ("page:downloads", "down", "Téléchargements", "Ctrl+J"),
        ("", "", "", ""),
        ("bande-trouver", "find", "Rechercher dans la page", "Ctrl+F"),
        ("imprimer", "print", "Imprimer", "Ctrl+P"),
        ("zoom-plus", "zoom", "Agrandir la page", "Ctrl++"),
        ("zoom-moins", "zoom", "Réduire la page", "Ctrl+-"),
        ("outils-dev", "code", "Outils de développement", "F12"),
        ("", "", "", ""),
        ("page:settings", "gear", "Réglages et thèmes", "Ctrl+,"),
        ("quitter", "exit", "Quitter", "Ctrl+Q"),
    ] {
        if action.is_empty() {
            out += r#"<div class="sep"></div>"#;
            height += 11;
        } else {
            _ = write!(
                out,
                r#"<button class="ligne" data-a="{action}"{}>{}<span>{label}</span><kbd>{}</kbd></button>"#,
                if action == "rouvrir" && !closed { " disabled" } else { "" },
                icon(name),
                key(keys)
            );
            height += ROW_H;
        }
    }
    (out, height)
}

// ---------------------------------------------------------------- pages internes

pub fn newtab(store: &Store, private: bool) -> String {
    let config = &store.config;
    let mut out = String::new();
    if private {
        out += r#"<div class="horloge"><h1>Onglet privé</h1><p>L’historique et les cookies de cet onglet ne sont pas conservés.<br>Votre fournisseur d’accès et les sites visités voient toujours votre navigation.</p></div>"#;
    } else if config.clock {
        out += r#"<div class="horloge"><div id="heure"></div><div id="date"></div></div>"#;
    }
    if config.search {
        _ = write!(
            out,
            r#"<div class="chercher"><label class="recherche"><input id="chercher" spellcheck="false" data-i="{}" data-touches="aller" placeholder="Rechercher avec {}" aria-label="Rechercher" autocomplete="off"><button class="ico" data-a="aller" data-lit="chercher" aria-label="Rechercher" title="Rechercher">{}</button></label><div id="propositions"></div></div>"#,
            if private { "" } else { "chercher" },
            esc(nav::engine(config).0),
            icon("search"),
        );
    }
    if config.tiles && !private {
        out += &tiles(config);
    }
    out
}

fn tiles(config: &Config) -> String {
    let mut out = String::from(r#"<div class="raccourcis">"#);
    for link in &config.shortcuts {
        let (url, name) = (esc(&link.url), esc(&link.title));
        // Icône demandée au site lui-même ; sans réponse, l'initiale reste.
        let site = link.url.split('/').take(3).collect::<Vec<_>>().join("/");
        _ = write!(
            out,
            r#"<div class="raccourci"><button data-a="ouvrir-ici" data-m="ouvrir-fond" data-v="{url}" title="{url}"><span class="logo">{}<img src="{}/favicon.ico" alt="" referrerpolicy="no-referrer" draggable="false"></span><span class="coupe">{name}</span></button><button class="x" data-a="raccourci-moins" data-v="{url}" aria-label="Retirer {name}" title="Retirer">{}</button></div>"#,
            letter(link),
            esc(&site),
            icon("x"),
        );
    }
    _ = write!(
        out,
        r#"<button class="raccourci plus" popovertarget="ajout" aria-label="Ajouter un raccourci" title="Ajouter un raccourci">{}</button></div><form id="ajout" class="carte" popover><h2>Nouveau raccourci</h2><input id="ajout-url" class="champ" autofocus placeholder="Adresse, par exemple youtube.com" aria-label="Adresse" autocomplete="off" spellcheck="false"><input id="ajout-nom" class="champ" maxlength="40" placeholder="Nom (facultatif)" aria-label="Nom" autocomplete="off"><button class="btn fort" data-a="raccourci-plus" data-lit="ajout-url ajout-nom">Ajouter</button></form>"#,
        icon("plus"),
    );
    out
}

pub fn error(url: &str, reason: &str) -> String {
    format!(
        r#"<h1>Impossible d’ouvrir cette page</h1><p style="user-select:text">{}</p><p style="margin:14px 0 24px">Vérifiez l’adresse et votre connexion, puis réessayez.<br>Détail technique : {}</p><button class="btn fort" data-a="reessayer">Réessayer</button>"#,
        esc(url),
        esc(reason),
    )
}

const BRAND: &str =
    concat!(r#"<header class="marque"><b>Ferrox</b><span>v"#, env!("CARGO_PKG_VERSION"), "</span></header>");

/// En-tête commun : nom, puis pages internes en onglets. Le titre reste pour les lecteurs d'écran.
fn page_head(here: &str) -> String {
    let title = PAGES.iter().find(|p| p.0 == here).map_or("", |p| p.1);
    let links: String = PAGES[1..5]
        .iter()
        .map(|(id, name)| {
            let class = if *id == here { r#" class="ici" aria-current="page""# } else { "" };
            format!(r#"<button data-a="ici:{id}"{class}>{name}</button>"#)
        })
        .collect();
    format!(r#"{BRAND}<nav>{links}</nav><h1 class="lu">{title}</h1>"#)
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
    format!(
        r#"{}<div class="actions"><input class="champ" data-i="hist-cherche" placeholder="Rechercher dans l’historique" aria-label="Rechercher dans l’historique"><span id="vider"><button class="btn" data-a="hist-vider">Effacer l’historique et les cookies</button></span></div><div id="liste" class="liste">{}</div>"#,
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

#[derive(Clone, Copy, PartialEq)]
pub enum DlState {
    Running,
    Done,
    Failed,
}

#[derive(Clone)]
pub struct Download {
    pub id: u32,
    pub path: PathBuf,
    pub percent: i32,
    pub received: i64,
    pub total: i64,
    pub state: DlState,
}

fn size(bytes: i64) -> String {
    let mo = bytes as f64 / 1e6;
    if mo >= 1000.0 { format!("{:.2} Go", mo / 1000.0) } else { format!("{mo:.1} Mo") }.replace('.', ",")
}

pub fn downloads(list: &[Download]) -> String {
    let mut out = format!(r#"{}<div class="liste">"#, page_head("downloads"));
    if list.is_empty() {
        out += "<p>Aucun téléchargement depuis l’ouverture de Ferrox.</p>";
    }
    for d in list.iter().rev() {
        let name = d.path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        _ = write!(out, r#"<div class="element"><span class="titre coupe" style="flex:1">{}</span>"#, esc(&name));
        let id = d.id;
        out += &match d.state {
            DlState::Running => format!(
                r#"<span class="adresse">{} sur {}</span><progress max="100" value="{}"></progress><button class="btn" data-a="dl-stop" data-id="{id}">Annuler</button>"#,
                size(d.received),
                if d.total > 0 { size(d.total) } else { "taille inconnue".into() },
                d.percent.max(0)
            ),
            DlState::Done => format!(
                r#"<span class="adresse">{}</span><button class="btn" data-a="dl-ouvrir" data-id="{id}">Ouvrir</button><button class="btn" data-a="dl-dossier" data-id="{id}">Afficher dans le dossier</button>"#,
                size(d.received)
            ),
            DlState::Failed => r#"<span class="adresse">Interrompu</span>"#.into(),
        };
        out += "</div>";
    }
    out + "</div>"
}

pub fn theme_grid(config: &Config) -> String {
    let card = |t: &Theme| {
        format!(
            r#"<button class="theme" data-a="theme" data-v="{}" aria-pressed="{}"><span class="mini" style="--c0:{};--c1:{};--c2:{};--c3:{};--c4:{}"><i class="o"></i><i class="b"><i class="c"></i><i class="a"></i></i></span><span class="nom coupe">{}</span></button>"#,
            esc(&t.id),
            t.id == config.current_theme().id,
            t.frame,
            t.bar,
            t.field,
            t.text,
            t.accent,
            esc(&t.name)
        )
    };
    Theme::builtin().iter().chain(&config.custom_themes).map(card).collect()
}

/// Accents proposés en un clic.
const ACCENTS: [&str; 8] = ["#d66c46", "#e5484d", "#f0a92b", "#46a758", "#12a594", "#3b8ff0", "#8b7cf6", "#e0559f"];

pub fn theme_editor(config: &Config) -> String {
    let mut theme = config.current_theme().clone();
    let mut out = String::from(r#"<div class="accents" role="group" aria-label="Couleur d’accent">"#);
    for color in ACCENTS {
        _ = write!(
            out,
            r#"<button id="accent-{}" data-a="accent" data-v="{color}" style="background:{color}" aria-label="Accent {color}" aria-pressed="{}"></button>"#,
            &color[1..],
            theme.accent == color
        );
    }
    out += r#"</div><div class="couleurs">"#;
    for (key, label, color) in theme.colors_mut() {
        _ = write!(out, r#"<label><input type="color" data-i="couleur:{key}" value="{color}">{label}</label>"#);
    }
    out + "</div>"
}

/// Nom et suppression, pour un thème personnel seulement.
pub fn theme_owner(config: &Config) -> String {
    let theme = config.current_theme();
    if !config.custom_themes.iter().any(|t| t.id == theme.id) {
        return "<p>Changez une couleur : une copie personnelle du thème est créée, l’original reste intact.</p>"
            .into();
    }
    format!(
        r#"<div class="actions"><input id="theme-nom" class="champ" data-i="theme-nom" value="{}" maxlength="40" aria-label="Nom du thème"><button class="btn" data-a="theme-suppr">Supprimer ce thème</button></div>"#,
        esc(&theme.name)
    )
}

fn module_grid(config: &Config) -> String {
    let active = modules::current(config).id;
    let card = |m: &modules::Module| {
        let t = Theme::builtin().iter().find(|t| t.id == m.theme).unwrap_or(&Theme::builtin()[0]);
        format!(
            r#"<button id="module-{id}" class="module" data-a="module" data-v="{id}" aria-pressed="{}"><span class="mini m-{id}{}" style="--c0:{};--c1:{};--c2:{};--c3:{};--c4:{};--r:{}px"><i class="o"></i><i class="b"><i class="c"></i><i class="a"></i></i></span><b>{}</b><small>{}</small></button>"#,
            m.id == active,
            if m.side_tabs { " cote" } else { "" },
            t.frame,
            t.bar,
            t.field,
            t.text,
            t.accent,
            m.radius / 2,
            m.name,
            m.about,
            id = m.id,
        )
    };
    MODULES.iter().map(card).collect()
}

struct Section {
    id: &'static str,
    name: &'static str,
    icon: &'static str,
    html: String,
}

fn card(title: &str, about: &str, content: &str) -> String {
    let about = if about.is_empty() { String::new() } else { format!("<p>{about}</p>") };
    format!(r#"<div class="carte"><h2>{title}</h2>{about}{content}</div>"#)
}

/// Une ligne de réglage. L'aide se déplie avec « ? ».
fn line(tag: &str, label: &str, help: &str, control: &str) -> String {
    let (button, help) = if help.is_empty() {
        (String::new(), String::new())
    } else {
        (
            format!(
                r#"<button type="button" class="aide" aria-expanded="false" aria-label="Aide : {label}">?</button>"#
            ),
            format!("<small hidden>{help}</small>"),
        )
    };
    format!(r#"<{tag} class="reglage"><span>{label}</span>{button}{control}{help}</{tag}>"#)
}

fn setting(label: &str, help: &str, control: &str) -> String {
    line("label", label, help, control)
}

fn check(key: &str, on: bool) -> String {
    format!(r#"<input type="checkbox" data-i="regler:{key}"{}>"#, if on { " checked" } else { "" })
}

fn range(key: &str, value: u32, min: u32, max: u32, unit: &str) -> String {
    format!(
        r#"<span class="curseur"><input type="range" data-i="regler:{key}" min="{min}" max="{max}" value="{value}"><output>{value}</output>{unit}</span>"#
    )
}

fn field(key: &str, value: &str, hint: &str) -> String {
    format!(
        r#"<input class="champ" data-i="regler:{key}" value="{}" placeholder="{hint}" spellcheck="false">"#,
        esc(value)
    )
}

/// Choix côte à côte : tout est visible, un clic suffit.
fn choice(label: &str, help: &str, key: &str, value: &str, options: &[(&str, &str)]) -> String {
    let options: String = options
        .iter()
        .map(|(id, name)| {
            let checked = if *id == value { " checked" } else { "" };
            format!(
                r#"<label><input type="radio" name="{key}" value="{id}" data-i="regler:{key}"{checked}><span>{name}</span></label>"#
            )
        })
        .collect();
    line("div", label, help, &format!(r#"<span class="choix" role="radiogroup" aria-label="{label}">{options}</span>"#))
}

fn modules_section(config: &Config) -> String {
    card(
        "Modules",
        "Un clic change toute l’apparence. Tout reste modifiable ensuite.",
        &format!(r#"<div class="modules">{}</div>"#, module_grid(config)),
    )
}

fn colors_section(config: &Config) -> String {
    card(
        "Couleurs",
        "L’accent, puis chaque partie de l’interface.",
        &format!(r#"<div id="editeur">{}</div><div id="perso">{}</div>"#, theme_editor(config), theme_owner(config)),
    ) + &card("Thèmes", "", &format!(r#"<div id="themes" class="themes">{}</div>"#, theme_grid(config)))
}

fn wallpaper_section(config: &Config) -> String {
    // Pas d'attribut « accept » : selon le système, la boîte cachait les vidéos, ou tous les fichiers.
    let import = r#"<label class="btn large">Importer un fond d’écran<input type="file" data-i="fond"></label><p id="retour-fond" role="status"></p>"#;
    let rows = [
        setting("Afficher le fond d’écran", "", &check("wallpaper", config.wallpaper)),
        setting(
            "Assombrir",
            "Garde l’heure et les textes lisibles.",
            &range("wallpaper_dim", config.wallpaper_dim, 0, 90, " %"),
        ),
    ]
    .concat();
    card(
        "Votre fond",
        "Image, GIF ou WebP animé, vidéo WebM, MP4 ou MOV, jusqu’à 1 Go. Les vidéos H.264 sont converties une fois pour toutes : gardez cette page ouverte pendant ce temps.",
        import,
    ) + &card("Son affichage", "Sur la page Nouvel onglet", &rows)
}

fn widgets_section(config: &Config) -> String {
    let rows = [
        setting(
            "Barre de recherche",
            "Utilise le moteur choisi dans Réglages, Navigation.",
            &check("search", config.search),
        ),
        setting(
            "Raccourcis",
            "Vos sites, ajoutés un par un avec « + ». Ferrox n’en ajoute aucun de lui-même.",
            &check("tiles", config.tiles),
        ),
        setting("Horloge", "L’heure et la date de votre ordinateur.", &check("clock", config.clock)),
    ]
    .concat();
    card("Sur votre page", "Affichés dans le nouvel onglet", &rows)
}

fn interface_section(config: &Config) -> String {
    let tabs = [
        choice(
            "Position",
            "",
            "side_tabs",
            if config.side_tabs { "true" } else { "false" },
            &[("false", "En haut"), ("true", "Sur le côté")],
        ),
        choice(
            "Forme",
            "",
            "tab_style",
            &config.tab_style,
            &[("plein", "Intégrés"), ("detache", "Détachés"), ("souligne", "Soulignés")],
        ),
    ]
    .concat();
    let text = [
        choice(
            "Densité",
            "",
            "density",
            &config.density.to_string(),
            &[("0", "Compacte"), ("1", "Normale"), ("2", "Aérée")],
        ),
        setting("Arrondi des angles", "", &range("radius", config.radius, 0, 20, " px")),
        setting("Taille du texte", "", &range("font_size", config.font_size, 11, 18, " px")),
        setting(
            "Police",
            "Poppins est fournie avec Ferrox. Sinon, le nom d’une police installée. Vide : police du système.",
            &field("font", &config.font, "Police du système"),
        ),
    ]
    .concat();
    let bars = [
        setting(
            "Barre de favoris",
            "Elle apparaît dès que vous ajoutez un favori avec l’étoile.",
            &check("bookmarks_bar", config.bookmarks_bar),
        ),
        setting("Bouton d’accueil", "", &check("home_button", config.home_button)),
        setting(
            "Barre de titre du système",
            "Prend effet au prochain démarrage.",
            &check("native_frame", config.native_frame),
        ),
    ]
    .concat();
    card("Onglets", "", &tabs) + &card("Texte et formes", "", &text) + &card("Barres", "", &bars)
}

fn browsing_section(config: &Config) -> String {
    let mut engines: Vec<(&str, &str)> = nav::ENGINES.iter().map(|e| (e.0, e.1)).collect();
    engines.push(("perso", "Autre"));
    let search = [
        choice("Moteur", "", "engine", &config.engine, &engines),
        setting(
            "Adresse de l’autre moteur",
            "En https://, où %s remplace la recherche. Utilisée si « Autre » est choisi.",
            &field("custom_engine", &config.custom_engine, "https://exemple.fr/?q=%s"),
        ),
        setting(
            "Suggestions de Google",
            "Avec le moteur Google, ce que vous tapez dans la barre lui est envoyé au fil de la frappe, sans vos cookies, jusqu’à ce que cela forme une adresse. Rien en onglet privé.",
            &check("web_suggest", config.web_suggest),
        ),
    ]
    .concat();
    let tabs = [
        setting("Page d’accueil", "Vide : page Nouvel onglet.", &field("home", &config.home, "ferrox://newtab")),
        setting("Rouvrir les onglets au démarrage", "", &check("restore", config.restore)),
        setting("Demander où enregistrer chaque fichier", "", &check("ask_download", config.ask_download)),
        choice(
            "Mettre en veille les onglets inactifs",
            "Libère leur mémoire. Un onglet qui joue du son, utilise le micro ou contient un formulaire commencé reste actif.",
            "sleep_minutes",
            &config.sleep_minutes.to_string(),
            &[("5", "5 min"), ("15", "15 min"), ("30", "30 min"), ("60", "1 h"), ("0", "Jamais")],
        ),
    ]
    .concat();
    card("Moteur de recherche", "", &search) + &card("Onglets et fichiers", "", &tabs)
}

fn import_section(sources: &[Source]) -> String {
    let found: String = sources
        .iter()
        .map(|s| {
            let id = esc(&s.id);
            let button = format!(r#"<button class="btn fort" data-a="importer" data-v="{id}">Importer</button>"#);
            line("div", &esc(&s.name), "", &button)
        })
        .collect();
    let none = "<p>Ni Chrome, ni Brave, ni Edge n’a été trouvé sur cet ordinateur.</p>";
    let file = r#"<label class="btn">Parcourir…<input type="file" multiple data-i="import-fichier"></label>"#;
    let rows = format!(
        r#"<p id="retour-import" role="status"></p>{}{}"#,
        if found.is_empty() { none } else { &found },
        setting(
            "Depuis un fichier",
            "Favoris exportés par n’importe quel navigateur (.html), ou historique Chrome obtenu avec Google Takeout (.json).",
            file,
        ),
    );
    card(
        "Importer",
        "Favoris et historique d’un autre navigateur. Rien n’est envoyé sur Internet. Les mots de passe et les connexions aux sites ne peuvent pas être repris.",
        &rows,
    )
}

fn advanced_section(config: &Config) -> String {
    let shared = serde_json::to_string_pretty(config.current_theme()).unwrap_or_default();
    card(
        "CSS personnalisé",
        "Appliqué à toute l’interface de Ferrox, pas aux sites. Cette page-ci l’ignore : vous pourrez toujours revenir le corriger.",
        &format!(
            r#"<textarea data-i="regler:css" spellcheck="false" aria-label="CSS personnalisé" placeholder=".onglet {{ font-weight: 600 }}">{}</textarea>"#,
            esc(&config.css)
        ),
    ) + &card(
        "Partager un thème",
        "Copiez ce texte pour partager le thème actuel, ou collez celui d’un autre puis importez-le.",
        &format!(
            r#"<textarea id="partage" spellcheck="false" aria-label="Thème au format JSON">{}</textarea><div class="actions"><button class="btn fort" data-a="theme-import" data-lit="partage">Importer ce thème</button><span id="retour" role="status"></span></div>"#,
            esc(&shared)
        ),
    )
}

/// Boutons des rubriques et rubriques. Tout est envoyé d'un coup ; pont.js montre celle choisie.
fn sections(list: Vec<Section>) -> (String, String) {
    list.into_iter().fold(Default::default(), |(mut menu, mut body), Section { id, name, icon: image, html }| {
        let image = if image.is_empty() { String::new() } else { icon(image) };
        _ = write!(menu, r#"<button id="aller-{id}" data-rubrique="{id}">{image}{name}</button>"#);
        _ = write!(body, r#"<section data-nom="{id}" aria-label="{name}" hidden>{html}</section>"#);
        (menu, body)
    })
}

pub fn settings(config: &Config, sources: &[Source]) -> String {
    let (menu, body) = sections(vec![
        Section { id: "modules", name: "Modules", icon: "module", html: modules_section(config) },
        Section { id: "couleurs", name: "Couleurs", icon: "drop", html: colors_section(config) },
        Section { id: "fonds", name: "Fond d’écran", icon: "image", html: wallpaper_section(config) },
        Section { id: "widgets", name: "Nouvel onglet", icon: "home", html: widgets_section(config) },
        Section { id: "interface", name: "Interface", icon: "max", html: interface_section(config) },
        Section { id: "navigation", name: "Navigation", icon: "url", html: browsing_section(config) },
        Section { id: "importer", name: "Importer", icon: "down", html: import_section(sources) },
        Section { id: "avance", name: "Avancé", icon: "code", html: advanced_section(config) },
    ]);
    format!(
        r#"{}<div class="volets"><aside><input id="filtre" type="search" class="champ" placeholder="Chercher un réglage" aria-label="Chercher un réglage" autocomplete="off">{menu}</aside><div class="rubriques">{body}<p id="rien" hidden>Aucun réglage ne correspond.</p></div></div>"#,
        page_head("settings")
    )
}

/// Panneau de la page Nouvel onglet : l'essentiel, avec le résultat visible derrière.
pub fn panel(config: &Config) -> String {
    let (menu, body) = sections(vec![
        Section { id: "fonds", name: "Fonds", icon: "", html: wallpaper_section(config) },
        Section { id: "widgets", name: "Widgets", icon: "", html: widgets_section(config) },
        Section { id: "style", name: "Style", icon: "", html: modules_section(config) + &colors_section(config) },
    ]);
    format!(
        r#"{BRAND}<nav>{menu}</nav><div class="rubriques">{body}</div><footer><button class="btn large" data-a="ici:settings">Tous les réglages</button></footer>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVIL: &str = r#"<img src=x onerror="alert(1)">'&"#;

    #[test]
    fn web_text_is_always_escaped() {
        let tab = TabInfo { id: 1, url: EVIL.into(), title: EVIL.into(), icon: EVIL.into(), ..Default::default() };
        let mut store = Store::load(std::path::Path::new("/inexistant"));
        store.visit(EVIL);
        store.toggle_bookmark(EVIL, EVIL);
        store.config.css = "</style><script>".into();
        store.config.shortcuts = vec![Link { url: EVIL.into(), title: EVIL.into(), folder: String::new() }];
        store.config.font = "x;}</style>".into();
        let download =
            Download { id: 1, path: EVIL.into(), percent: 0, received: 0, total: 0, state: DlState::Running };
        let html = [
            tab_row(&store.config, &[&tab], 1),
            tab_column(&[&tab], 1),
            bookmarks_bar(&store.config, &store.bookmarks),
            suggestions(&nav::suggest(&store, EVIL), None),
            permission_band(EVIL, EVIL),
            auth_band(EVIL),
            newtab(&store, false),
            error(EVIL, EVIL),
            history(&store),
            bookmarks(&store),
            downloads(&[download]),
            settings(&store.config, &[]),
            panel(&store.config),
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
        assert!(shell("settings", "", "", "", "").is_some() && shell("autre", "", "", "", "").is_none());
    }
}
