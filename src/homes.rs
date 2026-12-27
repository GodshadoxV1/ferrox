//! Pages d'accueil : chacune a ses widgets, son fond, ses raccourcis et ses couleurs.
//!
//! Les réglages ordinaires (`widgets`, `wall`, `shortcuts`…) décrivent toujours la page affichée.
//! Changer de page range ces réglages dans la page quittée, puis sort ceux de la page choisie.

use crate::{
    store::{Config, Link},
    view::{esc, icon},
    widgets::{self, Widget},
};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::HashSet, fmt::Write, mem::swap};

pub const MAX: usize = 12;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub id: u32,
    pub name: String,
    pub icon: String,
    /// Thème de cette page seulement ; vide : celui du navigateur.
    pub theme: String,
    /// Heures de début et de fin où la page s'affiche d'elle-même ; égales : jamais.
    pub from: u32,
    pub to: u32,
    widgets: Vec<Widget>,
    shortcuts: Vec<Link>,
    wallpaper: bool,
    wall: String,
    wall_every: String,
    wall_from: String,
    wall_color: u32,
    wallpaper_dim: u32,
    wall_blur: u32,
    wall_light: u32,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            id: 1,
            name: "Personnelle".into(),
            icon: "home".into(),
            theme: String::new(),
            from: 0,
            to: 0,
            widgets: Vec::new(),
            shortcuts: Vec::new(),
            wallpaper: false,
            wall: String::new(),
            wall_every: "non".into(),
            wall_from: "tous".into(),
            wall_color: 100,
            wallpaper_dim: 35,
            wall_blur: 0,
            wall_light: 100,
        }
    }
}

/// Modèles : identifiant, nom, icône, disposition, thème.
pub const TEMPLATES: [(&str, &str, &str, &str, &str); 6] = [
    ("perso", "Personnelle", "home", "ferrox", ""),
    ("productivite", "Productivité", "coche", "tableau", "nord"),
    ("travail", "Travail", "cible", "travail", ""),
    ("jeux", "Jeux", "manette", "jeux", "neon"),
    ("minimale", "Minimaliste", "soleil", "minimal", "givre"),
    ("multimedia", "Multimédia", "note", "multimedia", "rosepine"),
];

impl Home {
    /// Échange les réglages de la page avec ceux de Ferrox.
    fn swap(&mut self, c: &mut Config) {
        swap(&mut self.widgets, &mut c.widgets);
        swap(&mut self.shortcuts, &mut c.shortcuts);
        swap(&mut self.wallpaper, &mut c.wallpaper);
        swap(&mut self.wall, &mut c.wall);
        swap(&mut self.wall_every, &mut c.wall_every);
        swap(&mut self.wall_from, &mut c.wall_from);
        swap(&mut self.wallpaper_dim, &mut c.wallpaper_dim);
        swap(&mut self.wall_color, &mut c.wall_color);
        swap(&mut self.wall_blur, &mut c.wall_blur);
        swap(&mut self.wall_light, &mut c.wall_light);
    }
}

pub fn current(config: &Config) -> Option<&Home> {
    config.homes.iter().find(|h| h.id == config.home_id)
}

/// Affiche une autre page. Rend faux si elle n'existe pas ou l'est déjà.
pub fn show(config: &mut Config, id: u32) -> bool {
    let at = |id: u32| config.homes.iter().position(|h| h.id == id);
    let (Some(old), Some(new)) = (at(config.home_id), at(id)) else { return false };
    if old == new {
        return false;
    }
    let mut homes = std::mem::take(&mut config.homes);
    homes[old].swap(config);
    homes[new].swap(config);
    config.homes = homes;
    config.home_id = id;
    true
}

/// Crée une page d'après un modèle, ou en copiant celle affichée (« copie »), et l'affiche.
pub fn create(config: &mut Config, template: &str) -> bool {
    if config.homes.len() >= MAX {
        return false;
    }
    if config.homes.is_empty() {
        config.homes.push(Home::default()); // la page actuelle, qui n'avait pas encore de nom
        config.home_id = 1;
    }
    let id = config.homes.iter().map(|h| h.id).max().unwrap_or(0) + 1;
    let mut home = if template == "copie" {
        // Un échange dans un sens puis dans l'autre laisse à la copie tout ce que montre la page.
        let mut copy = config.clone();
        let mut home = current(config).cloned().unwrap_or_default();
        home.swap(&mut copy);
        Home { name: format!("{} (copie)", home.name), from: 0, to: 0, ..home }
    } else {
        let Some(&(_, name, icon, preset, theme)) = TEMPLATES.iter().find(|t| t.0 == template) else { return false };
        // Le fond choisi reste le même tant que l'utilisateur n'en donne pas un à cette page.
        Home {
            name: name.into(),
            icon: icon.into(),
            theme: theme.into(),
            widgets: widgets::preset(preset),
            shortcuts: config.shortcuts.clone(),
            wallpaper: config.wallpaper && theme.is_empty(),
            wall: config.wall.clone(),
            ..Home::default()
        }
    };
    home.id = id;
    config.homes.push(home);
    show(config, id);
    renumber(config);
    true
}

/// Supprime une page ; la dernière reste toujours.
pub fn remove(config: &mut Config, id: u32) {
    if config.homes.len() < 2 {
        return;
    }
    if config.home_id == id
        && let Some(other) = config.homes.iter().map(|h| h.id).find(|other| *other != id)
    {
        show(config, other);
    }
    config.homes.retain(|h| h.id != id);
}

/// Un minuteur désigne son widget par un numéro : aucun ne doit servir sur deux pages.
pub fn renumber(config: &mut Config) {
    let elsewhere = config.homes.iter().filter(|h| h.id != config.home_id);
    let taken: HashSet<u32> = elsewhere.flat_map(|h| h.widgets.iter().map(|w| w.id)).collect();
    let last = taken.iter().copied().chain(config.widgets.iter().map(|w| w.id)).max().unwrap_or(0);
    let twice = config.widgets.iter_mut().filter(|w| taken.contains(&w.id));
    for (widget, id) in twice.zip(last + 1..) {
        widget.id = id;
    }
}

/// Widgets de toutes les pages, celle affichée d'abord.
pub fn all_widgets(config: &Config) -> impl Iterator<Item = &Widget> {
    let elsewhere = config.homes.iter().filter(|h| h.id != config.home_id).flat_map(|h| &h.widgets);
    config.widgets.iter().chain(elsewhere)
}

/// Widget d'un minuteur, sur n'importe quelle page.
pub fn widget(config: &Config, id: u32) -> Option<&Widget> {
    all_widgets(config).find(|w| w.id == id)
}

/// Réglages tels que les voit la page Nouvel onglet : son thème passe avant celui du navigateur.
pub fn dressed(config: &Config) -> Cow<'_, Config> {
    match current(config) {
        Some(home) if !home.theme.is_empty() && config.theme_named(&home.theme).is_some() => {
            Cow::Owned(Config { theme: home.theme.clone(), ..config.clone() })
        }
        _ => Cow::Borrowed(config),
    }
}

/// Page qui doit prendre la main à cette heure : celle dont la plage commence, ou, au démarrage, est en cours.
pub fn due(config: &Config, hour: u32, starting: bool) -> Option<u32> {
    // 22 h à 6 h passe minuit : la durée se compte modulo 24.
    let inside = |h: &&Home| (hour + 24 - h.from) % 24 < (h.to + 24 - h.from) % 24;
    config.homes.iter().find(|h| inside(h) && (starting || h.from == hour)).map(|h| h.id)
}

/// Page à rendre quand une plage se termine : la première qui n'a pas d'horaire.
pub fn over(config: &Config, hour: u32) -> Option<u32> {
    let ends = current(config).is_some_and(|h| h.from != h.to && h.to == hour);
    ends.then(|| config.homes.iter().find(|h| h.from == h.to).map(|h| h.id)).flatten()
}

/// Données lues dans un fichier : pages valables, numéros distincts, page affichée connue.
pub fn clean(config: &mut Config) {
    config.homes.truncate(MAX);
    let mut seen = HashSet::new();
    config.homes.retain(|h| h.id != 0 && seen.insert(h.id));
    for home in &mut config.homes {
        widgets::clean(&mut home.widgets);
        home.name = home.name.chars().take(30).collect();
        (home.from, home.to) = (home.from.min(23), home.to.min(23));
    }
    if current(config).is_none() {
        config.home_id = config.homes.first().map_or(0, |h| h.id);
    }
}

/// Boutons au bas de la page Nouvel onglet.
pub fn dock(config: &Config) -> String {
    if config.homes.len() < 2 {
        return String::new();
    }
    let mut out = String::from(r#"<nav class="pages" data-w="pages" aria-label="Pages d’accueil">"#);
    for home in &config.homes {
        let here = home.id == config.home_id;
        _ = write!(
            out,
            r#"<button data-a="page-choix" data-id="{}" title="{name}" aria-label="{name}"{}>{}<span>{name}</span></button>"#,
            home.id,
            if here { r#" aria-current="true""# } else { "" },
            icon(&home.icon),
            name = esc(&home.name),
        );
    }
    out + "</nav>"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(config: &Config) -> Vec<&str> {
        config.widgets.iter().map(|w| w.kind.as_str()).collect()
    }

    #[test]
    fn each_page_keeps_its_own_settings() {
        let mut config = Config { wall_blur: 12, ..Config::default() };
        assert!(dock(&config).is_empty() && create(&mut config, "minimale"));
        assert_eq!((kinds(&config), config.wall_blur), (vec!["horloge", "recherche"], 0));
        config.shortcuts = vec![Link { url: "https://jeu.fr/".into(), ..Link::default() }];
        assert!(show(&mut config, 1) && !show(&mut config, 1) && !show(&mut config, 9));
        assert_eq!((config.widgets.len(), config.wall_blur, config.shortcuts.len()), (3, 12, 0));
        show(&mut config, 2);
        assert_eq!((config.widgets.len(), config.shortcuts.len()), (2, 1));
        assert_eq!(dressed(&config).theme, "givre");

        // Enregistré puis relu, rien ne se mélange.
        let mut again: Config = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        clean(&mut again);
        show(&mut again, 1);
        assert_eq!((again.widgets.len(), again.wall_blur), (3, 12));
    }

    #[test]
    fn copies_and_removals_leave_the_rest_alone() {
        let mut config = Config { wall_blur: 7, ..Config::default() };
        create(&mut config, "copie");
        assert_eq!((config.homes.len(), config.wall_blur, config.widgets.len()), (2, 7, 3));
        // Aucun numéro de widget ne sert deux fois.
        let ids: HashSet<u32> =
            config.widgets.iter().map(|w| w.id).chain(config.homes[0].widgets.iter().map(|w| w.id)).collect();
        assert_eq!(ids.len(), 6);
        assert!(widget(&config, 1).is_some() && widget(&config, 5).is_some() && widget(&config, 50).is_none());
        remove(&mut config, 2);
        assert_eq!((config.homes.len(), config.home_id, config.widgets.len()), (1, 1, 3));
        remove(&mut config, 1);
        assert_eq!(config.homes.len(), 1);
    }

    #[test]
    fn hours_open_and_close_a_page() {
        let mut config = Config::default();
        create(&mut config, "travail");
        config.homes[1].from = 9;
        config.homes[1].to = 18;
        assert_eq!((due(&config, 9, false), due(&config, 10, false), due(&config, 10, true)), (Some(2), None, Some(2)));
        assert_eq!((over(&config, 18), over(&config, 12), due(&config, 18, true)), (Some(1), None, None));
        (config.homes[1].from, config.homes[1].to) = (22, 6);
        assert_eq!((due(&config, 2, true), due(&config, 7, true)), (Some(2), None));
    }
}
