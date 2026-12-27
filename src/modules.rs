//! Modules d'apparence prêts à l'emploi : une matière (assets/modules.css), un thème et des réglages assortis.
//! Tout reste modifiable ensuite : le module ne fait que poser un point de départ.

use crate::{
    store::{Config, Theme},
    view::TOOLS,
    widgets::{self, Widget},
};
use serde::{Deserialize, Serialize};

pub struct Module {
    /// Sert de classe CSS : `mod-<id>`.
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub theme: &'static str,
    pub tab_style: &'static str,
    pub side_tabs: bool,
    pub radius: u32,
    pub density: u32,
    pub font: &'static str,
}

#[rustfmt::skip]
pub const MODULES: [Module; 8] = [
    Module { id: "ferrox", name: "Ferrox", about: "Terre cuite sur brun chaud, cartes et pastilles.",
        theme: "ferrox", tab_style: "plein", side_tabs: false, radius: 12, density: 1, font: "Poppins" },
    Module { id: "verre", name: "Liquid Glass", about: "Verre translucide, reflets et halos colorés.",
        theme: "verre", tab_style: "detache", side_tabs: false, radius: 16, density: 2, font: "" },
    Module { id: "linear", name: "Linear", about: "Noir profond, traits fins, onglets sur le côté.",
        theme: "linear", tab_style: "plein", side_tabs: true, radius: 6, density: 0, font: "Inter" },
    Module { id: "notion", name: "Notion", about: "Page blanche, gris doux, rien qui dépasse.",
        theme: "notion", tab_style: "plein", side_tabs: true, radius: 5, density: 1, font: "" },
    Module { id: "terminal", name: "Terminal", about: "Phosphore vert, chasse fixe, angles droits.",
        theme: "terminal", tab_style: "souligne", side_tabs: false, radius: 0, density: 0, font: "Menlo, Consolas, monospace" },
    Module { id: "neon", name: "Néon", about: "Nuit violette, lueurs roses, horizon rétro.",
        theme: "neon", tab_style: "souligne", side_tabs: false, radius: 10, density: 1, font: "" },
    Module { id: "material", name: "Material", about: "Pilules, aplats pastel, beaucoup d’air.",
        theme: "material", tab_style: "detache", side_tabs: false, radius: 20, density: 2, font: "Roboto" },
    Module { id: "brut", name: "Néo-brutaliste", about: "Contours noirs, ombres dures, couleurs franches.",
        theme: "brut", tab_style: "detache", side_tabs: false, radius: 4, density: 2, font: "" },
];

/// Module actif ; un identifiant inconnu (fichier d'une autre version) retombe sur l'apparence d'origine.
pub fn current(config: &Config) -> &'static Module {
    MODULES.iter().find(|m| m.id == config.module).unwrap_or(&MODULES[0])
}

pub fn apply(config: &mut Config, id: &str) {
    let Some(module) = MODULES.iter().find(|m| m.id == id) else { return };
    config.module = module.id.into();
    config.theme = module.theme.into();
    config.tab_style = module.tab_style.into();
    config.side_tabs = module.side_tabs;
    config.radius = module.radius;
    config.density = module.density;
    config.font = module.font.into();
}

/// Apparence échangée entre utilisateurs. Tout est facultatif, sauf le thème.
///
/// shortcut: échange par texte, faute de serveur. Une bibliothèque en ligne demanderait un hébergement, une
/// modération et une signature des paquets.
#[derive(Serialize, Deserialize)]
struct Shared {
    #[serde(flatten)]
    theme: Theme,
    #[serde(default)]
    look: Option<Look>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Look {
    module: String,
    tab_style: String,
    side_tabs: bool,
    radius: u32,
    density: u32,
    font: String,
    font_size: u32,
    border: u32,
    glass_blur: u32,
    glass_opacity: u32,
    toolbar: Vec<String>,
    widgets: Vec<Widget>,
}

impl Default for Look {
    fn default() -> Self {
        Look::of(&Config::default())
    }
}

impl Look {
    fn of(c: &Config) -> Self {
        // Les textes des widgets (ville, messages) sont personnels : seule leur place est partagée.
        let mut widgets = c.widgets.clone();
        for widget in &mut widgets {
            for key in ["ville", "texte", "dossier", "fuseau"] {
                widget.opt.remove(key);
            }
        }
        Self {
            module: c.module.clone(),
            tab_style: c.tab_style.clone(),
            side_tabs: c.side_tabs,
            radius: c.radius,
            density: c.density,
            font: c.font.clone(),
            font_size: c.font_size,
            border: c.border,
            glass_blur: c.glass_blur,
            glass_opacity: c.glass_opacity,
            toolbar: c.toolbar.clone(),
            widgets,
        }
    }
}

pub fn share(config: &Config) -> String {
    let shared = Shared { theme: config.current_theme().clone(), look: Some(Look::of(config)) };
    serde_json::to_string_pretty(&shared).unwrap_or_default()
}

/// Boutons connus, sans doublon, avec toujours la barre d'adresse et le menu : sans lui, plus de réglages.
pub fn clean_toolbar(list: &mut Vec<String>) {
    let mut seen = Vec::new();
    list.retain(|id| {
        let fresh = (id == "adresse" || TOOLS.iter().any(|t| t.0 == id)) && !seen.contains(id);
        seen.push(id.clone());
        fresh
    });
    if !list.iter().any(|id| id == "adresse") {
        list.insert(0, "adresse".into());
    }
    if !list.iter().any(|id| id == "menu") {
        list.push("menu".into());
    }
}

/// Applique une apparence reçue. Un thème seul, d'une version antérieure, marche aussi.
pub fn receive(config: &mut Config, text: &str) -> bool {
    let Ok(Shared { theme, look }) = serde_json::from_str::<Shared>(text) else { return false };
    if !theme.is_valid() {
        return false;
    }
    if Theme::builtin().contains(&theme) {
        config.theme = theme.id;
    } else {
        config.add_theme(theme);
    }
    if let Some(mut look) = look {
        clean_toolbar(&mut look.toolbar);
        widgets::clean(&mut look.widgets);
        config.module = look.module;
        config.tab_style = look.tab_style;
        config.side_tabs = look.side_tabs;
        config.radius = look.radius.min(20);
        config.density = look.density.min(2);
        config.font = look.font.chars().take(80).collect();
        config.font_size = look.font_size.clamp(11, 18);
        config.border = look.border.min(4);
        config.glass_blur = look.glass_blur.min(40);
        config.glass_opacity = look.glass_opacity.min(100);
        config.toolbar = look.toolbar;
        config.widgets = look.widgets;
    }
    config.auto_theme = false;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Theme;

    #[test]
    fn every_module_is_complete_and_reversible() {
        let css = include_str!("../assets/modules.css");
        for module in &MODULES {
            assert!(Theme::builtin().iter().any(|t| t.id == module.theme), "thème de {}", module.id);
            assert!(css.contains(&format!(".mod-{}", module.id)), "style de {}", module.id);
        }
        let mut config = Config { css: "a{}".into(), engine: "qwant".into(), ..Config::default() };
        apply(&mut config, "linear");
        assert!(config.side_tabs && current(&config).id == "linear" && config.current_theme().id == "linear");
        apply(&mut config, "inconnu");
        assert_eq!(config.module, "linear");
        apply(&mut config, "ferrox");
        let expected = Config { css: "a{}".into(), engine: "qwant".into(), ..Config::default() };
        assert_eq!(serde_json::to_string(&config).unwrap(), serde_json::to_string(&expected).unwrap());
    }

    #[test]
    fn an_appearance_can_be_shared_without_personal_data() {
        let mut config = Config::default();
        apply(&mut config, "neon");
        config.toolbar = ["menu", "adresse", "ambiance"].map(String::from).into();
        let id = widgets::add(&mut config, "meteo").unwrap();
        config.widgets.iter_mut().find(|w| w.id == id).unwrap().set("ville", "Rennes");
        let text = share(&config);
        assert!(!text.contains("Rennes"));
        let mut other = Config::default();
        assert!(receive(&mut other, &text));
        assert_eq!((other.theme.as_str(), &other.toolbar, other.widgets.len()), ("neon", &config.toolbar, 4));
        let trap = text.replace("\"adresse\"", "\"piege\"").replace("\"radius\": 10", "\"radius\": 9999");
        assert!(receive(&mut other, &trap));
        assert_eq!((other.toolbar.join(" ").as_str(), other.radius), ("adresse menu ambiance", 20));
        assert!(!receive(&mut other, "{}") && !receive(&mut other, "x"));
    }
}
