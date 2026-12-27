//! Modules d'apparence prêts à l'emploi : une matière (assets/modules.css), un thème et des réglages assortis.
//! Tout reste modifiable ensuite : le module ne fait que poser un point de départ.

use crate::store::Config;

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
    Module { id: "ferrox", name: "Ferrox", about: "L’apparence d’origine, sobre et chaude.",
        theme: "ferrox", tab_style: "plein", side_tabs: false, radius: 8, density: 1, font: "" },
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Theme;

    #[test]
    fn every_module_is_complete_and_reversible() {
        let css = include_str!("../assets/modules.css");
        for module in &MODULES {
            assert!(Theme::builtin().iter().any(|t| t.id == module.theme), "thème de {}", module.id);
            assert!(module.id == "ferrox" || css.contains(&format!(".mod-{}", module.id)), "style de {}", module.id);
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
}
