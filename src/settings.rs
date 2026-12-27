//! Réglages, panneau de la page Nouvel onglet, assistant de démarrage et mots de passe.
//!
//! Chaque commande de ces pages agit : rien n'y est décoratif, et ce que Ferrox ne sait pas faire est dit.

use crate::{
    ext::Extension,
    import::{PARTS, Preview, Source},
    keys,
    modules::{self, MODULES},
    nav,
    profiles::Profile,
    store::{Config, Store, Theme, Wall},
    vault::{KEEPER, Vault},
    view::{BRAND, TOOLS, esc, icon, page_head},
    widgets::{self, Field, KINDS, PRESETS, Widget},
};
use std::{collections::BTreeMap, fmt::Write};

/// Ce que les réglages montrent et qui n'est pas dans les réglages.
#[derive(Default)]
pub struct Facts {
    pub sources: Vec<Source>,
    pub extensions: Vec<(Extension, bool)>,
    /// Extensions chargées au démarrage : tout écart demande de relancer Ferrox.
    pub loaded: String,
    pub prism: bool,
    pub engine: String,
    pub engine_warning: String,
    pub engine_said: String,
    /// Copies automatiques : moment et nombre de favoris.
    pub copies: Vec<(u64, usize)>,
    pub blocked: u32,
    pub list_said: String,
    pub profiles: Vec<Profile>,
    pub profile_said: String,
    /// Action dont on attend le nouveau raccourci.
    pub capture: String,
    /// Moteur en cours de modification.
    pub editing: String,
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
    // Le bouton d'aide suit le réglage : un `<label>` désigne son premier contrôle. `style.css` le remet près du nom.
    // Nom explicite : sinon les lecteurs d'écran y ajoutent celui du bouton.
    let control = if tag == "label" && !button.is_empty() && !control.contains("aria-label") {
        control.replacen("<input ", &format!(r#"<input aria-label="{label}" "#), 1)
    } else {
        control.into()
    };
    format!(r#"<{tag} class="reglage"><span>{label}</span>{control}{button}{help}</{tag}>"#)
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

fn options(value: &str, list: &[(&str, &str)]) -> String {
    list.iter()
        .map(|(id, name)| {
            format!(
                r#"<option value="{}"{}>{}</option>"#,
                esc(id),
                if *id == value { " selected" } else { "" },
                esc(name)
            )
        })
        .collect()
}

fn select(input: &str, value: &str, list: &[(&str, &str)]) -> String {
    format!(r#"<select data-i="{input}">{}</select>"#, options(value, list))
}

fn action(label: &str, help: &str, name: &str, act: &str) -> String {
    line("div", label, help, &format!(r#"<button class="btn" data-a="{act}">{name}</button>"#))
}

// ---------------------------------------------------------------- apparence

fn mode_card(config: &Config) -> String {
    let themes = |dark: bool| -> Vec<(&str, &str)> {
        let all = Theme::builtin().iter().chain(&config.custom_themes);
        all.filter(|t| t.is_dark() == dark).map(|t| (t.id.as_str(), t.name.as_str())).collect()
    };
    let mode = if config.auto_theme {
        "auto"
    } else if config.current_theme().is_dark() {
        "sombre"
    } else {
        "clair"
    };
    let rows = [
        choice(
            "Mode",
            "Automatique suit le réglage clair ou sombre de votre ordinateur.",
            "mode",
            mode,
            &[("clair", "Clair"), ("sombre", "Sombre"), ("auto", "Automatique")],
        ),
        setting("Thème clair", "", &select("regler:theme_light", &config.theme_light, &themes(false))),
        setting("Thème sombre", "", &select("regler:theme_dark", &config.theme_dark, &themes(true))),
    ];
    card("Clair ou sombre", "", &rows.concat())
}

fn style_section(config: &Config) -> String {
    let grid = format!(r#"<div class="modules">{}</div>"#, module_grid(config));
    card("Styles", "Un clic change toute l’apparence. Tout reste modifiable ensuite.", &grid)
        + &mode_card(config)
        + &card(
            "Couleurs",
            "L’accent, puis chaque partie de l’interface.",
            &format!(
                r#"<div id="editeur">{}</div><div id="perso">{}</div>"#,
                theme_editor(config),
                theme_owner(config)
            ),
        )
        + &card("Thèmes", "", &format!(r#"<div id="themes" class="themes">{}</div>"#, theme_grid(config)))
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
    ];
    let text = [
        choice(
            "Densité",
            "",
            "density",
            &config.density.to_string(),
            &[("0", "Compacte"), ("1", "Normale"), ("2", "Aérée")],
        ),
        setting("Taille du texte", "", &range("font_size", config.font_size, 11, 18, " px")),
        setting(
            "Police",
            "Poppins est fournie avec Ferrox. Sinon, le nom d’une police installée. Vide : police du système.",
            &field("font", &config.font, "Police du système"),
        ),
    ];
    let shapes = [
        setting("Arrondi des angles", "", &range("radius", config.radius, 0, 20, " px")),
        setting("Épaisseur des bordures", "", &range("border", config.border, 0, 4, " px")),
        setting(
            "Flou du verre",
            "Surfaces posées sur le fond d’écran.",
            &range("glass_blur", config.glass_blur, 0, 40, " px"),
        ),
        setting("Opacité du verre", "", &range("glass_opacity", config.glass_opacity, 0, 100, " %")),
        setting("Animations", "", &check("animations", config.animations)),
    ];
    let bars = [
        setting(
            "Largeur du panneau latéral",
            "Notes et sites épinglés, par le bouton de la barre d’outils.",
            &range("panel_width", config.panel_width as u32, 300, 700, " px"),
        ),
        setting(
            "Barre de favoris",
            "Elle apparaît dès que vous ajoutez un favori avec l’étoile.",
            &check("bookmarks_bar", config.bookmarks_bar),
        ),
        setting(
            "Barre de titre du système",
            "Prend effet au prochain démarrage.",
            &check("native_frame", config.native_frame),
        ),
    ];
    card("Onglets", "", &tabs.concat())
        + &toolbar_card(config)
        + &card("Texte", "", &text.concat())
        + &card("Formes et effets", "", &shapes.concat())
        + &card("Barres", "", &bars.concat())
}

fn toolbar_card(config: &Config) -> String {
    let name = |id: &str| TOOLS.iter().find(|t| t.0 == id).map(|t| (t.1, t.2));
    let mut out = String::from(r#"<div class="outils" data-range="outils-ordre">"#);
    for id in &config.toolbar {
        let (image, label) = match name(id) {
            Some(found) => found,
            None if id == "adresse" => ("url", "Barre d’adresse"),
            None => continue,
        };
        let remove = if id == "adresse" || id == "menu" {
            String::new()
        } else {
            format!(
                r#"<button class="x" data-a="outil-moins" data-v="{id}" aria-label="Retirer : {label}" title="Retirer">{}</button>"#,
                icon("x")
            )
        };
        _ = write!(
            out,
            r#"<span id="outil-{id}" class="jeton" draggable="true" tabindex="0" data-cle="{id}" title="Glisser, ou flèches du clavier">{}{label}{remove}</span>"#,
            icon(image)
        );
    }
    out += r#"</div><div class="outils reserve">"#;
    for (id, image, label) in TOOLS.iter().filter(|t| !config.toolbar.iter().any(|b| b == t.0)) {
        _ = write!(
            out,
            r#"<button class="jeton" data-a="outil-plus" data-v="{id}">{}{label}{}</button>"#,
            icon(image),
            icon("plus")
        );
    }
    out += "</div>";
    card(
        "Barre d’outils",
        "Glissez pour réordonner. Ce qui précède la barre d’adresse est à gauche, le reste à droite.",
        &out,
    )
}

// ---------------------------------------------------------------- page Nouvel onglet

fn wall_grid(config: &Config) -> String {
    let current = config.current_wall().map(|w| w.id.as_str());
    let mut out = String::from(r#"<div class="fonds">"#);
    for wall in &config.walls {
        let Wall { id, name, video, favorite, .. } = wall;
        let (id, name) = (esc(id), esc(name));
        _ = write!(
            out,
            r#"<div class="vignette"><button id="fond-{id}" data-a="fond-choix" data-v="{id}" aria-pressed="{}" title="{name}" aria-label="{name}">{}<img src="/mini?{id}" alt="" loading="lazy" draggable="false">{}</button><button class="ico oeil" data-apercu="{id}" data-film="{video}" title="Aperçu" aria-label="Aperçu de {name}">{}</button><button class="ico coeur" data-a="fond-coeur" data-v="{id}" aria-pressed="{favorite}" title="Favori" aria-label="Favori : {name}">{}</button><button class="ico" data-a="fond-moins" data-v="{id}" title="Supprimer" aria-label="Supprimer {name}">{}</button></div>"#,
            current == Some(wall.id.as_str()),
            icon("image"),
            if *video { r#"<span class="puce">Vidéo</span>"# } else { "" },
            icon("oeil"),
            icon("coeur"),
            icon("x"),
        );
    }
    out + "</div>"
}

fn albums(config: &Config) -> Vec<&str> {
    let mut list: Vec<&str> = config.walls.iter().map(|w| w.album.as_str()).filter(|a| !a.is_empty()).collect();
    list.sort_unstable();
    list.dedup();
    list
}

fn wallpaper_section(config: &Config) -> String {
    // Pas d'attribut « accept » : selon le système, la boîte cachait les vidéos, ou tous les fichiers.
    let import = format!(
        r#"{}<label class="btn large">Ajouter des fonds d’écran<input type="file" multiple data-i="fond"></label><p id="retour-fond" role="status"></p>"#,
        if config.walls.is_empty() { String::new() } else { wall_grid(config) }
    );
    let mut from = vec![("tous", "Tous"), ("favoris", "Favoris")];
    from.extend(albums(config).into_iter().map(|a| (a, a)));
    let mut rows = vec![
        setting("Afficher le fond d’écran", "", &check("wallpaper", config.wallpaper)),
        setting(
            "Assombrir",
            "Garde l’heure et les textes lisibles.",
            &range("wallpaper_dim", config.wallpaper_dim, 0, 90, " %"),
        ),
        setting("Flou", "", &range("wall_blur", config.wall_blur, 0, 60, " px")),
        setting("Luminosité", "", &range("wall_light", config.wall_light, 30, 170, " %")),
        setting("Couleurs", "0 % : noir et blanc.", &range("wall_color", config.wall_color, 0, 200, " %")),
        setting(
            "Animer les vidéos et les GIF",
            "Coupé : l’image reste fixe, et le processeur se repose.",
            &check("wall_motion", config.wall_motion),
        ),
    ];
    if let Some(wall) = config.current_wall() {
        rows.push(setting(
            "Collection de ce fond",
            "Un nom libre, par exemple « Mer ». Sert à choisir les fonds qui défilent.",
            &format!(
                r#"<input class="champ" data-c="fond-album" value="{}" placeholder="Aucune" maxlength="30">"#,
                esc(&wall.album)
            ),
        ));
    }
    let mut turn = vec![setting(
        "Changer de fond",
        "",
        &select(
            "regler:wall_every",
            &config.wall_every,
            &[
                ("non", "Jamais"),
                ("onglet", "À chaque nouvel onglet"),
                ("15", "Toutes les 15 min"),
                ("60", "Toutes les heures"),
                ("1440", "Chaque jour"),
                ("moments", "Selon le moment de la journée"),
            ],
        ),
    )];
    if config.wall_every == "moments" {
        let mut from = vec![("", "Ne rien changer")];
        from.extend(albums(config).into_iter().map(|a| (a, a)));
        from.push(("favoris", "Favoris"));
        for (n, name) in
            ["Matin, de 6 h à 12 h", "Après-midi, de 12 h à 18 h", "Soir, de 18 h à 22 h", "Nuit, de 22 h à 6 h"]
                .into_iter()
                .enumerate()
        {
            turn.push(setting(name, "", &select(&format!("regler:wall_moment{n}"), &config.wall_moments[n], &from)));
        }
    } else {
        turn.push(setting("Parmi", "", &select("regler:wall_from", &config.wall_from, &from)));
    }
    turn.push(setting("Au hasard", "Évite les fonds vus récemment.", &check("wall_random", config.wall_random)));
    turn.push(action("Fond suivant", "", "Changer maintenant", "fond-suivant"));
    if !config.wall_past.is_empty() {
        turn.push(action("Fond précédent", "Les 30 derniers sont retenus.", "Revenir", "fond-precedent"));
    }
    if config.walls.iter().all(|w| w.album.is_empty()) && config.wall_every == "moments" {
        turn.push(r#"<p class="alerte">Rangez d’abord vos fonds dans des collections : « Son affichage », puis « Collection de ce fond ».</p>"#.into());
    }
    card(
        "Bibliothèque",
        "Image, GIF ou WebP animé, vidéo WebM, MP4 ou MOV, jusqu’à 1 Go. Les vidéos H.264 sont converties une fois pour toutes : gardez cette page ouverte pendant ce temps.",
        &(import
            + &setting(
                "Ramener les images géantes à la 4K",
                "Une photo de 50 mégapixels occupe 200 Mo de mémoire, pour le même résultat à l’écran.",
                &check("wall_shrink", config.wall_shrink),
            )),
    ) + &card("Son affichage", "Sur la page Nouvel onglet", &rows.concat())
        + &card("Défilement", "", &turn.concat())
}

fn widget_field(widget: &Widget, option: &widgets::Opt) -> String {
    let value = widget.get(option.key);
    let at = format!("widget:{}:{}", widget.id, option.key);
    let control = match &option.field {
        Field::Text(hint) => {
            format!(r#"<input class="champ" data-c="{at}" value="{}" placeholder="{hint}" maxlength="80">"#, esc(value))
        }
        Field::Lines(hint) => format!(
            r#"<textarea data-c="{at}" placeholder="{hint}" aria-label="{}">{}</textarea>"#,
            option.name,
            esc(value)
        ),
        Field::Range(min, max, unit) => format!(
            r#"<span class="curseur"><input type="range" data-i="{at}" min="{min}" max="{max}" value="{value}"><output>{value}</output>{unit}</span>"#
        ),
        Field::Choice(list) => select(&at, value, list),
        Field::Color => format!(r#"<input type="color" data-i="{at}" value="{}">"#, esc(value)),
    };
    setting(option.name, "", &control)
}

fn homes_card(config: &Config) -> String {
    let mut rows = String::new();
    let hours: Vec<(String, String)> = (0..24).map(|h| (h.to_string(), format!("{h} h"))).collect();
    let hours: Vec<(&str, &str)> = hours.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let mut themes = vec![("", "Couleurs du navigateur")];
    themes.extend(Theme::builtin().iter().chain(&config.custom_themes).map(|t| (t.id.as_str(), t.name.as_str())));
    for home in &config.homes {
        let id = home.id;
        let here = id == config.home_id;
        _ = write!(
            rows,
            r#"<details id="page-{id}" class="reglage-widget"><summary>{}<span>{}</span>{}</summary>{}{}{}<div class="actions"><button class="btn" data-a="page-moins" data-id="{id}" data-sur="Confirmer la suppression"{}>Supprimer</button></div></details>"#,
            icon(&home.icon),
            esc(&home.name),
            if here {
                r#"<small>affichée</small>"#.into()
            } else {
                format!(r#"<button class="btn" data-a="page-choix" data-id="{id}">Afficher</button>"#)
            },
            setting(
                "Nom",
                "",
                &format!(r#"<input class="champ" data-c="page:{id}:nom" value="{}" maxlength="30">"#, esc(&home.name))
            ),
            setting(
                "Couleurs",
                "Pour cette page seulement.",
                &select(&format!("page:{id}:theme"), &home.theme, &themes)
            ),
            setting(
                "Afficher d’elle-même",
                "De telle heure à telle heure. Deux heures égales : jamais.",
                &(select(&format!("page:{id}:debut"), &home.from.to_string(), &hours)
                    + &select(&format!("page:{id}:fin"), &home.to.to_string(), &hours)),
            ),
            if config.homes.len() < 2 { " disabled" } else { "" },
        );
    }
    rows += r#"<div class="outils">"#;
    for (id, name, image, ..) in crate::homes::TEMPLATES {
        _ = write!(rows, r#"<button class="jeton" data-a="page-plus" data-v="{id}">{}{name}</button>"#, icon(image));
    }
    rows += r#"<button class="jeton" data-a="page-plus" data-v="copie">Copier la page affichée</button></div>"#;
    card(
        "Pages d’accueil",
        "Chaque page garde ses widgets, son fond, ses raccourcis et ses couleurs. Les réglages ci-dessous sont ceux de la page affichée.",
        &rows,
    )
}

fn widgets_section(config: &Config) -> String {
    let mut list = String::new();
    for widget in &config.widgets {
        let Some(kind) = widgets::kind(&widget.kind) else { continue };
        let id = widget.id;
        let fields: String = widget.options().map(|o| widget_field(widget, o)).collect();
        _ = write!(
            list,
            r#"<details id="reglages-{id}" class="reglage-widget"><summary><span>{}</span><input type="checkbox" data-i="widget-visible:{id}" aria-label="Afficher : {}"{}></summary><p>{}</p>{fields}<div class="actions"><button class="btn" data-a="widget-double" data-id="{id}">Dupliquer</button><button class="btn" data-a="widget-moins" data-id="{id}">Supprimer</button></div></details>"#,
            kind.name,
            kind.name,
            if widget.off { "" } else { " checked" },
            kind.about,
        );
    }
    let mut add = String::from(r#"<div class="outils">"#);
    for kind in &KINDS {
        _ = write!(
            add,
            r#"<button class="jeton" data-a="widget-plus" data-v="{}" title="{}">{}{}</button>"#,
            kind.id,
            kind.about,
            kind.name,
            icon("plus")
        );
    }
    add += "</div>";
    let mut saved = String::from(r#"<div class="outils">"#);
    for (id, name) in PRESETS {
        _ = write!(saved, r#"<button class="jeton" data-a="disposition" data-v="{id}">{name}</button>"#);
    }
    for (n, layout) in config.layouts.iter().enumerate() {
        let name = esc(&layout.name);
        _ = write!(
            saved,
            r#"<span class="jeton"><button data-a="disposition-perso" data-id="{n}">{name}</button><button class="x" data-a="disposition-moins" data-id="{n}" aria-label="Supprimer {name}">{}</button></span>"#,
            icon("x")
        );
    }
    saved += r#"</div><div class="actions"><input id="disposition-nom" class="champ" placeholder="Nom de la disposition" aria-label="Nom de la disposition" maxlength="40"><button class="btn" data-a="disposition-plus" data-lit="disposition-nom">Enregistrer l’actuelle</button><button class="btn" data-a="widgets-defaire">Annuler le dernier changement</button></div>"#;
    let move_all =
        r#"<div class="actions"><button class="btn fort" data-edition>Déplacer et redimensionner</button></div>"#;
    homes_card(config)
        + &card("Sur votre page", "Dépliez un widget pour le régler.", &(list + move_all))
        + &card("Ajouter", "", &add)
        + &card(
            "Dispositions",
            "Changer de disposition remplace les widgets affichés. « Annuler » revient en arrière.",
            &saved,
        )
}

fn focus_card(config: &Config) -> String {
    let rows = [setting(
        "Fermer ces sites pendant une séance",
        "Tant qu’un Pomodoro est en phase de travail. Une page déjà ouverte le reste.",
        &check("focus_block", config.focus_block),
    )];
    card(
        "Mode concentration",
        "",
        &format!(
            r#"{}<textarea data-i="regler:focus_sites" aria-label="Sites à fermer, un par ligne" spellcheck="false" placeholder="Un site par ligne">{}</textarea>"#,
            rows.concat(),
            esc(&config.focus_sites)
        ),
    )
}

// ---------------------------------------------------------------- navigation

fn engines_section(config: &Config, facts: &Facts) -> String {
    let current = nav::engine(config).id;
    let mut out = String::new();
    for engine in &config.engines {
        let (id, name) = (esc(&engine.id), esc(&engine.name));
        if facts.editing == engine.id {
            out += &engine_form(&engine.id, &engine.name, &engine.key, &engine.url);
            continue;
        }
        let key = if engine.key.is_empty() { String::new() } else { format!("<kbd>{}</kbd>", esc(&engine.key)) };
        _ = write!(
            out,
            r#"<div class="reglage moteur"><span class="corps"><b>{name}</b>{key}<small class="coupe">{}</small></span><button class="btn" data-a="moteur" data-v="{id}" aria-pressed="{}">{}</button><button class="ico" data-a="moteur-modifier" data-v="{id}" title="Modifier" aria-label="Modifier {name}">{}</button>{}</div>"#,
            esc(&engine.url),
            engine.id == current,
            if engine.id == current { "Par défaut" } else { "Choisir" },
            icon("crayon"),
            if config.engines.len() > 1 {
                format!(
                    r#"<button class="ico" data-a="moteur-moins" data-v="{id}" title="Supprimer" aria-label="Supprimer {name}">{}</button>"#,
                    icon("x")
                )
            } else {
                String::new()
            },
        );
    }
    if facts.editing.is_empty() {
        out += r#"<div class="actions"><button class="btn" data-a="moteur-modifier" data-v="+">Ajouter un moteur</button><button class="btn" data-a="moteurs-origine">Remettre ceux d’origine</button></div>"#;
    } else if facts.editing == "+" {
        out += &engine_form("+", "", "", "");
    }
    out += r#"<p id="retour-moteur" role="status"></p>"#;
    let google = setting(
        "Suggestions de Google",
        "Avec le moteur Google, ce que vous tapez dans la barre lui est envoyé au fil de la frappe, sans vos cookies, jusqu’à ce que cela forme une adresse. Rien en onglet privé.",
        &check("web_suggest", config.web_suggest),
    );
    card(
        "Moteurs",
        "Dans la barre d’adresse, un mot-clé suivi d’une espace choisit le moteur : « g recherche » pour Google, « b recherche » pour Brave.",
        &out,
    ) + &card("Suggestions", "", &google)
}

fn engine_form(id: &str, name: &str, key: &str, url: &str) -> String {
    format!(
        r#"<div class="formulaire"><input type="hidden" id="moteur-id" value="{}"><input id="moteur-nom" class="champ" value="{}" placeholder="Nom" aria-label="Nom" maxlength="40"><input id="moteur-cle" class="champ" value="{}" placeholder="Mot-clé" aria-label="Mot-clé" maxlength="12"><input id="moteur-url" class="champ large" value="{}" placeholder="https://exemple.fr/?q=%s" aria-label="Adresse, où %s remplace la recherche" spellcheck="false" maxlength="500"><div class="actions"><button class="btn fort" data-a="moteur-garder" data-lit="moteur-id moteur-nom moteur-cle moteur-url">Enregistrer</button><button class="btn" data-a="moteur-modifier" data-v="">Annuler</button></div></div>"#,
        esc(id),
        esc(name),
        esc(key),
        esc(url)
    )
}

/// Les deux langues dans l'intitulé : il faut pouvoir le lire pour en changer.
fn language(config: &Config) -> String {
    choice(
        "Langue de Ferrox · Language",
        "Les textes de Chromium, comme certains messages d’erreur, suivent au prochain démarrage.",
        "language",
        &config.language,
        &[("fr", "Français"), ("en", "English")],
    )
}

fn browsing_section(config: &Config) -> String {
    let start = [
        setting("Page d’accueil", "Vide : page Nouvel onglet.", &field("home", &config.home, "ferrox://newtab")),
        setting("Rouvrir les onglets au démarrage", "", &check("restore", config.restore)),
    ];
    let sleep = choice(
        "Mettre en veille les onglets inactifs",
        "Libère leur mémoire. Un onglet qui joue du son, utilise le micro ou contient un formulaire commencé reste actif.",
        "sleep_minutes",
        &config.sleep_minutes.to_string(),
        &[("5", "5 min"), ("15", "15 min"), ("30", "30 min"), ("60", "1 h"), ("0", "Jamais")],
    );
    let languages = setting(
        "Langues demandées aux sites",
        "Codes séparés par des virgules, la préférée en premier. Prend effet au prochain démarrage.",
        &field("languages", &config.languages, "fr-FR, fr, en"),
    );
    card("Démarrage", "", &start.concat())
        + &card("Performance", "", &sleep)
        + &card("Langue", "", &(language(config) + &languages))
}

fn downloads_section(config: &Config, facts: &Facts) -> String {
    let folder = if config.download_dir.is_empty() { "Téléchargements" } else { &config.download_dir };
    let rows = [
        line(
            "div",
            "Dossier",
            "",
            &format!(
                r#"<span class="chemin coupe">{}</span><button class="btn" data-a="dossier-choix">Changer…</button>"#,
                esc(folder)
            ),
        ),
        setting("Demander où enregistrer chaque fichier", "", &check("ask_download", config.ask_download)),
        setting(
            "Ranger par type",
            "Images, Vidéos, Musique, Documents… chacun dans son sous-dossier. Le dossier choisi pour un site, depuis le cadenas, passe avant.",
            &check("sort_downloads", config.sort_downloads),
        ),
    ];
    let state = match (config.prism, facts.prism) {
        (false, _) => "Éteint : Ferrox télécharge lui-même.",
        (true, true) => "Prism est ouvert et répond. Vos prochains téléchargements lui seront confiés.",
        (true, false) => "Prism n’est pas ouvert, ou pas installé : Ferrox télécharge lui-même en attendant.",
    };
    let prism = [
        setting(
            "Confier les téléchargements à Prism",
            "Prism reçoit l’adresse du fichier et les cookies de ce site, comme avec sa propre extension. Jamais depuis un onglet privé. S’il refuse ou ne répond pas, Ferrox prend le relais.",
            &check("prism", config.prism),
        ),
        line(
            "div",
            "Site officiel",
            "Pour voir la progression ici, autorisez-le dans Prism, Réglages, « MCP & CLI ».",
            r#"<button class="btn" data-a="ouvrir-onglet" data-v="https://github.com/FortoGraphy/prism-download-manager/releases">Télécharger Prism</button>"#,
        ),
    ];
    card("Fichiers", "", &rows.concat())
        + &card(
            "Prism",
            "Un gestionnaire de téléchargements libre : plusieurs connexions, reprise, files d’attente.",
            &format!(r#"<p id="etat-prism" class="note">{state}</p>{}"#, prism.concat()),
        )
}

// ---------------------------------------------------------------- données

/// Aperçu d'un import : rien n'est repris avant « Importer ».
pub fn preview(preview: &Preview, store: &Store) -> String {
    let mut out = format!(r#"<div class="formulaire"><h3>{}</h3>"#, esc(&preview.from));
    for (part, name) in PARTS {
        let count = preview.found.count(part);
        if count == 0 {
            continue;
        }
        let known = preview.found.known(part, store);
        let detail = if known > 0 { format!("{count}, dont {known} déjà présents") } else { count.to_string() };
        out += &setting(
            &format!("{name} : {detail}"),
            "",
            &format!(
                r#"<input type="checkbox" data-i="import-choix:{part}"{}>"#,
                if preview.picked.contains(&part) { " checked" } else { "" }
            ),
        );
        let examples: Vec<String> = match part {
            "mots" => {
                preview.found.logins.iter().take(8).map(|l| format!("{} — {}", nav::host(&l.site), l.user)).collect()
            }
            "extensions" => preview.found.extensions.iter().take(20).map(|e| e.0.clone()).collect(),
            "moteurs" => preview.found.engines.iter().take(8).map(|e| e.name.clone()).collect(),
            _ => Vec::new(),
        };
        if !examples.is_empty() {
            let more = if count > examples.len() { "…" } else { "" };
            _ = write!(out, r#"<p class="exemples">{}{more}</p>"#, esc(&examples.join(" · ")));
        }
    }
    for note in &preview.found.notes {
        _ = write!(out, r#"<p class="exemples">{}</p>"#, esc(note));
    }
    out + r#"<div class="actions"><button class="btn fort" data-a="import-oui">Importer</button><button class="btn" data-a="import-non">Annuler</button></div></div>"#
}

fn import_card(facts: &Facts) -> String {
    let found: String = facts
        .sources
        .iter()
        .map(|s| {
            let button = format!(r#"<button class="btn" data-a="importer" data-v="{}">Examiner</button>"#, esc(&s.id));
            line("div", &esc(&s.name), "", &button)
        })
        .collect();
    let none = "<p>Ni Chrome, ni Brave, ni Edge, ni Firefox n’a été trouvé sur cet ordinateur.</p>";
    let rows = format!(
        r#"{}{}<p id="retour-import" role="status"></p><div id="apercu-import"></div>"#,
        if found.is_empty() { none } else { &found },
        action(
            "Depuis un fichier",
            "Archive de Google Takeout (.zip), favoris exportés (.html), mots de passe exportés (.csv), historique Chrome (.json).",
            "Choisir…",
            "import-ouvrir",
        ),
    );
    card("Importer", "Rien n’est envoyé sur Internet, et rien n’est repris avant votre accord.", &rows)
}

fn google_card() -> String {
    let rows = [
        line(
            "div",
            "Vos données Chrome",
            "Sur la page de Google, ne gardez que « Chrome », puis importez ici l’archive reçue.",
            r#"<button class="btn" data-a="ouvrir-onglet" data-v="https://takeout.google.com/settings/takeout/custom/chrome">Ouvrir Google Takeout</button>"#,
        ),
        line(
            "div",
            "Vos mots de passe Google",
            "Paramètres, puis « Exporter les mots de passe ». Importez le fichier CSV ici, puis supprimez-le.",
            r#"<button class="btn" data-a="ouvrir-onglet" data-v="https://passwords.google.com/options">Ouvrir le gestionnaire</button>"#,
        ),
        line(
            "div",
            "Vos services Google",
            "Vous vous y connectez comme sur n’importe quel site, sur la page de Google. Ferrox ne voit pas votre mot de passe.",
            r#"<button class="btn" data-a="ouvrir-onglet" data-v="https://accounts.google.com/">Se connecter</button>"#,
        ),
    ];
    card(
        "Compte Google",
        "La synchronisation de Chrome est réservée à Chrome : aucune API de Google ne donne vos favoris, votre historique ou vos mots de passe à un autre navigateur. Ferrox ne propose donc pas de « synchronisation Google ».",
        &rows.concat(),
    )
}

fn copies_card(facts: &Facts) -> String {
    let mut rows = String::new();
    for (when, marks) in &facts.copies {
        _ = write!(
            rows,
            r#"<div class="element"><span class="lien"><time data-t="{when}"></time><span class="adresse">{marks} favoris</span></span><button class="btn" data-a="copie-retour" data-id="{when}" data-sur="Remplacer et redémarrer">Reprendre</button></div>"#
        );
    }
    if rows.is_empty() {
        rows = "<p>La première copie se fait au prochain démarrage.</p>".into();
    }
    card(
        "Copies automatiques",
        "Réglages, favoris et tâches, chaque jour, sept copies au plus. L’état actuel est copié avant tout retour.",
        &format!(r#"<div class="liste copies">{rows}</div>"#),
    )
}

fn profiles_card(facts: &Facts) -> String {
    let mut rows = String::new();
    let here = crate::profiles::current();
    for Profile { id, name, open } in &facts.profiles {
        let name = esc(name);
        let state = if *id == here {
            "celui-ci"
        } else if *open {
            "ouvert"
        } else {
            ""
        };
        let end = if *id == 0 || *open {
            String::new()
        } else {
            format!(
                r#"<button class="btn" data-a="profil-moins" data-id="{id}" data-sur="Tout effacer ?">Supprimer</button>"#
            )
        };
        let enter = if *id == here {
            ""
        } else {
            &format!(r#"<button class="btn" data-a="profil" data-id="{id}">Ouvrir</button>"#)
        };
        _ = write!(
            rows,
            r#"<div class="profil"><input class="champ" data-c="profil-nom" data-id="{id}" value="{name}" maxlength="40" aria-label="Nom du profil"><small>{state}</small>{enter}<button class="btn" data-a="profil-double" data-id="{id}">Dupliquer</button>{end}</div>"#
        );
    }
    let tail = format!(
        r#"<div class="actions"><button class="btn fort" data-a="profil-plus">Nouveau profil</button></div><p id="retour-profil" role="status">{}</p>"#,
        esc(&facts.profile_said)
    );
    card(
        "Profils",
        "Chacun a ses favoris, son historique, ses extensions, ses mots de passe, ses cookies et sa fenêtre. Dupliquer copie réglages, favoris, tâches, fonds et extensions, jamais l’historique, les cookies ni les mots de passe. Pour transporter un profil, ouvrez-le puis utilisez Sauvegarde. Les liens cliqués dans d’autres logiciels s’ouvrent dans le profil principal.",
        &(rows + &tail),
    )
}

fn backup_card() -> String {
    let rows = [
        setting(
            "Joindre l’historique",
            "",
            r#"<input type="checkbox" id="sauver-historique" data-i="sauver-historique" checked>"#,
        ),
        setting(
            "Joindre les fonds, sons et extensions",
            "Le fichier peut devenir lourd.",
            r#"<input type="checkbox" id="sauver-medias" data-i="sauver-medias" checked>"#,
        ),
        action(
            "Sauvegarder",
            "Réglages, thèmes, dispositions, favoris, tâches, onglets. Jamais les mots de passe : exportez-les à part.",
            "Enregistrer sous…",
            "sauver",
        ),
        action(
            "Restaurer",
            "Remplace les données actuelles après un résumé. Les extensions restaurées restent éteintes jusqu’à votre accord.",
            "Choisir…",
            "restaurer",
        ),
    ];
    let tail = r#"<p id="retour-sauvegarde" role="status"></p>"#;
    card("Sauvegarde", "Un seul fichier, à garder ou à emporter sur un autre ordinateur.", &(rows.concat() + tail))
}

fn reset_card() -> String {
    let list = [
        ("apparence", "Apparence et interface"),
        ("accueil", "Page Nouvel onglet"),
        ("raccourcis", "Raccourcis clavier"),
        ("vie-privee", "Confidentialité"),
        ("tout", "Tous les réglages"),
    ];
    let rows: String = list
        .iter()
        .map(|(id, name)| line("div", name, "", &format!(r#"<button class="btn" data-a="remettre" data-v="{id}" data-sur="Confirmer">Remettre à zéro</button>"#)))
        .collect();
    card("Remettre à zéro", "Vos favoris, votre historique, vos fonds et vos mots de passe ne sont pas touchés.", &rows)
}

// ---------------------------------------------------------------- vie privée

fn privacy_section(store: &Store, facts: &Facts) -> String {
    let config = &store.config;
    let rows = [
        setting(
            "Bloquer les traqueurs connus",
            "Une centaine de régies et d’outils de mesure, quand un autre site les appelle. Ce n’est pas un bloqueur de publicités complet : pour cela, installez uBlock Origin Lite.",
            &check("block_trackers", config.block_trackers),
        ),
        line(
            "div",
            "Requêtes bloquées",
            "Depuis l’ouverture de Ferrox.",
            &format!("<output>{}</output>", facts.blocked),
        ),
        setting(
            "Bloquer les cookies tiers",
            "Certaines connexions par un autre site peuvent cesser de marcher.",
            &check("block_cookies", config.block_cookies),
        ),
        setting(
            "Demander à ne pas être suivi",
            "Un simple souhait : les sites sont libres de l’ignorer.",
            &check("do_not_track", config.do_not_track),
        ),
        setting(
            "Toujours en HTTPS",
            "Ferrox essaie l’adresse chiffrée, et demande avant d’ouvrir un site qui n’en a pas.",
            &check("https_only", config.https_only),
        ),
    ];
    let mut sites = String::new();
    for (site, answers) in &config.sites {
        for (name, yes) in answers {
            let (site, name) = (esc(site), esc(name));
            sites += &line(
                "div",
                &format!("{site}<small>{} : {name}</small>", if *yes { "Autorisé" } else { "Refusé" }),
                "",
                &format!(r#"<button class="btn" data-a="site-oubli" data-v="{site}">Oublier</button>"#),
            );
        }
    }
    if sites.is_empty() {
        sites = "<p>Aucun site n’a encore reçu de réponse.</p>".into();
    }
    let mut rules = String::new();
    for (site, rule) in &config.rules {
        let mut what = Vec::new();
        for (on, text) in [(rule.free, "rien de bloqué"), (rule.mute, "muet"), (rule.awake, "jamais en veille")] {
            if on {
                what.push(text.to_owned());
            }
        }
        if !rule.folder.is_empty() {
            what.push(format!("fichiers dans {}", esc(&rule.folder)));
        }
        let site = esc(site);
        rules += &line(
            "div",
            &format!("{site}<small>{}</small>", what.join(", ")),
            "",
            &format!(r#"<button class="btn" data-a="regle-moins" data-v="{site}">Retirer</button>"#),
        );
    }
    if rules.is_empty() {
        rules = "<p>Aucune règle. Cliquez sur le cadenas, à gauche de l’adresse, pour en créer une.</p>".into();
    }
    let mut stopped: BTreeMap<&str, u32> = BTreeMap::new();
    for (domain, count) in store.shield.values().flatten() {
        *stopped.entry(domain).or_default() += count;
    }
    let total: u32 = stopped.values().sum();
    let mut stopped: Vec<(&str, u32)> = stopped.into_iter().collect();
    stopped.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let mut log = format!("<p>{total} requêtes arrêtées en 30 jours, hors onglets privés.</p>");
    for (domain, count) in stopped.iter().take(12) {
        log += &line("div", &esc(domain), "", &format!("<output>{count}</output>"));
    }
    let list = format!(
        r#"<input class="champ" data-c="regler:list_url" value="{}" placeholder="https://…" aria-label="Adresse de la liste" spellcheck="false"><p id="liste-dit" role="status">{}</p><div class="actions"><button class="btn" data-a="liste-lire">Lire maintenant</button><button class="btn" data-a="liste-moins">Retirer</button></div>"#,
        esc(&config.list_url),
        esc(&facts.list_said),
    );
    let leaving = [
        setting(
            "L’historique",
            "Avec les onglets fermés, les téléchargements et le temps passé.",
            &check("wipe_history", config.wipe_history),
        ),
        setting(
            "Cookies, cache et données des sites",
            "Vous serez déconnecté partout à chaque fermeture. Vos extensions gardent leurs réglages.",
            &check("wipe_data", config.wipe_data),
        ),
    ];
    let clear =
        [action("Historique, cookies et cache", "Vous serez déconnecté des sites.", "Effacer", "hist-vider-oui")
            .replace("data-a=", r#"data-sur="Confirmer l’effacement" data-a="#)];
    card("Suivi", "", &rows.concat())
        + &card(
            "Autorisations des sites",
            "Caméra, micro, position, notifications… « Oublier » fera redemander.",
            &sites,
        )
        + &card("Règles par site", "", &rules)
        + &card("Traqueurs arrêtés", "Domaines les plus bloqués. Ferrox ne note pas sur quels sites.", &log)
        + &card(
            "Liste de blocage supplémentaire",
            "L’adresse d’une liste de domaines publiée par quelqu’un en qui vous avez confiance, relue chaque semaine. Ferrox n’en fournit aucune et ne comprend que les domaines entiers, pas toutes les règles d’EasyList.",
            &list,
        )
        + &card(
            "Effacer à la fermeture",
            "Après un arrêt brutal, l’effacement attend la fermeture suivante.",
            &leaving.concat(),
        )
        + &card("Effacer maintenant", "", &clear.concat())
}

pub fn extension_list(facts: &Facts, config: &Config) -> String {
    let mut out = String::new();
    for (extension, on) in &facts.extensions {
        let (dir, name) = (esc(&extension.dir), esc(&extension.name));
        let running = *on && crate::ext::is_loaded(&facts.loaded, &extension.dir);
        let page = |act: &str, file: &str, label: &str| {
            if file.is_empty() || !running {
                return String::new();
            }
            format!(r#"<button class="btn" data-a="{act}" data-v="{}">{label}</button>"#, esc(&extension.url(file)))
        };
        let wants: String = extension.wants.iter().take(12).map(|w| format!("<li>{}</li>", esc(w))).collect();
        _ = write!(
            out,
            r#"<div class="reglage extension"><span class="corps"><b>{name}</b> <small>{}</small><p>{}</p><ul>{wants}</ul></span><input type="checkbox" data-i="extension:{dir}" aria-label="Activer {name}"{}><div class="actions">{}{}<button class="btn" data-a="extension-moins" data-v="{dir}" data-sur="Confirmer">Supprimer</button></div></div>"#,
            esc(&extension.version),
            esc(&extension.about),
            if *on { " checked" } else { "" },
            page("panneau", &extension.popup, "Ouvrir"),
            page("ouvrir-onglet", &extension.options, "Options"),
        );
    }
    if out.is_empty() {
        out += "<p>Aucune extension installée.</p>";
    }
    if crate::ext::enabled(&config.extensions) != facts.loaded {
        out += r#"<div class="formulaire"><p>Ferrox doit redémarrer pour appliquer ces changements.</p><div class="actions"><button class="btn fort" data-a="relancer">Redémarrer</button></div></div>"#;
    }
    out
}

fn extensions_section(config: &Config, facts: &Facts) -> String {
    let add = r#"<div class="actions"><button class="btn fort" data-a="extension-plus">Installer un fichier .zip ou .crx…</button><button class="btn" data-a="extension-dossier">Un dossier…</button></div><p id="retour-extension" role="status"></p>"#;
    card(
        "Extensions Chrome",
        "Format Manifest V3. Chromium les isole et applique leurs permissions, listées ici : une extension qui lit tous les sites voit aussi votre banque. N’installez que ce que vous connaissez.",
        &format!(r#"<div id="extensions">{}</div>{add}"#, extension_list(facts, config)),
    ) + &card(
        "Ce qui ne marche pas",
        "Le Chrome Web Store n’installe rien ici : utilisez le fichier publié par l’auteur, souvent sur GitHub, ou l’import depuis Chrome. Il n’y a pas de mise à jour automatique : réinstallez la nouvelle version par-dessus. La fenêtre d’une extension s’ouvre dans le panneau latéral. Ses raccourcis clavier et son compteur sur le bouton ne sont pas repris. Ferrox ne montre pas ses onglets aux extensions : une fenêtre qui veut agir sur « l’onglet actif » n’en trouvera aucun. Celles qui agissent dans les pages ou filtrent le réseau ne sont pas gênées.",
        r#"<div class="actions"><button class="btn" data-a="ouvrir-onglet" data-v="https://github.com/uBlockOrigin/uBOL-home/releases">uBlock Origin Lite</button></div>"#,
    )
}

fn keys_section(config: &Config, facts: &Facts) -> String {
    let mut out = String::new();
    for action in &keys::ACTIONS {
        let label = keys::label(config, action.id);
        let control = if facts.capture == action.id {
            r#"<button class="btn fort" data-a="touche-annuler">Appuyez sur les touches…</button>"#.into()
        } else {
            format!(
                r#"<button class="btn touche" data-a="touche" data-v="{id}" aria-label="Changer : {}">{}</button>{}{}"#,
                action.name,
                if label.is_empty() { "Aucun".into() } else { esc(&label) },
                if label.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<button class="ico" data-a="touche-sans" data-v="{}" title="Retirer" aria-label="Retirer : {}">{}</button>"#,
                        action.id,
                        action.name,
                        icon("x")
                    )
                },
                if config.keys.contains_key(action.id) {
                    format!(
                        r#"<button class="ico" data-a="touche-origine" data-v="{}" title="Raccourci d’origine" aria-label="Raccourci d’origine : {}">{}</button>"#,
                        action.id,
                        action.name,
                        icon("history")
                    )
                } else {
                    String::new()
                },
                id = action.id,
            )
        };
        out += &line("div", action.name, "", &control);
    }
    card("Raccourcis clavier", "Cliquez sur un raccourci, puis appuyez sur les nouvelles touches.", &out)
}

// ---------------------------------------------------------------- avancé

fn advanced_section(config: &Config) -> String {
    card(
        "CSS personnalisé",
        "Appliqué à toute l’interface de Ferrox, pas aux sites. Cette page-ci l’ignore : vous pourrez toujours revenir le corriger.",
        &format!(
            r#"<textarea data-i="regler:css" spellcheck="false" aria-label="CSS personnalisé" placeholder=".onglet {{ font-weight: 600 }}">{}</textarea>"#,
            esc(&config.css)
        ),
    ) + &card(
        "Partager une apparence",
        "Thème, style, barre d’outils et disposition, sans vos fonds ni vos données. Copiez ce texte pour le partager, ou collez celui d’un autre. Le CSS personnalisé n’en fait pas partie : il pourrait masquer des avertissements.",
        &format!(
            r#"<textarea id="partage" spellcheck="false" aria-label="Apparence au format JSON">{}</textarea><div class="actions"><button class="btn fort" data-a="theme-import" data-lit="partage">Importer cette apparence</button><span id="retour" role="status"></span></div>"#,
            esc(&modules::share(config))
        ),
    ) + &reset_card()
}

fn about_section(facts: &Facts) -> String {
    let rows = [
        line("div", "Ferrox", "", concat!("<output>", env!("CARGO_PKG_VERSION"), "</output>")),
        line("div", "Chromium", "", &format!("<output>{}</output>", esc(&facts.engine))),
        action("Comparer à la dernière version de Chrome", &facts.engine_said, "Vérifier", "moteur-verifier"),
        action("Assistant de démarrage", "", "Revoir", "page:welcome"),
    ];
    let limits = concat!(
        "<ul><li>Netflix et les services à DRM (Widevine) ne se lisent pas, ni les vidéos H.264 des sites qui n’offrent rien d’autre.</li>",
        "<li>Ferrox ne se met pas à jour tout seul : installez la nouvelle version par-dessus, vos données sont gardées.</li>",
        "<li>L’application n’est pas signée : macOS et Windows affichent un avertissement à la première ouverture.</li>",
        "<li>Sur macOS 12, Chromium s’arrête à la version 150, qui ne reçoit plus de correctifs de sécurité.</li></ul>"
    );
    let warning = match facts.engine_warning.as_str() {
        "" => String::new(),
        text => card("Moteur à remplacer", "", &format!(r#"<p class="alerte">{}</p>"#, esc(text))),
    };
    warning + &card("Versions", "", &rows.concat()) + &card("Limites connues", "", limits)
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

/// Rubriques des réglages : identifiant, nom, icône.
pub const SECTIONS: [(&str, &str, &str); 15] = [
    ("apparence", "Apparence", "drop"),
    ("interface", "Interface", "max"),
    ("fonds", "Fonds d’écran", "image"),
    ("widgets", "Widgets", "module"),
    ("moteurs", "Recherche", "search"),
    ("navigation", "Navigation", "url"),
    ("telechargements", "Téléchargements", "down"),
    ("importer", "Import et Google", "archive"),
    ("confidentialite", "Confidentialité", "bouclier"),
    ("extensions", "Extensions", "puzzle"),
    ("raccourcis", "Raccourcis", "clavier"),
    ("profils", "Profils", "profil"),
    ("sauvegarde", "Sauvegarde", "copie"),
    ("avance", "Avancé", "code"),
    ("apropos", "À propos", "info"),
];

pub fn settings(store: &Store, facts: &Facts) -> String {
    let config = &store.config;
    let contents = [
        style_section(config),
        interface_section(config),
        wallpaper_section(config),
        widgets_section(config) + &focus_card(config),
        engines_section(config, facts),
        browsing_section(config),
        downloads_section(config, facts),
        import_card(facts) + &google_card(),
        privacy_section(store, facts),
        extensions_section(config, facts),
        keys_section(config, facts),
        profiles_card(facts),
        backup_card() + &copies_card(facts),
        advanced_section(config),
        about_section(facts),
    ];
    let list = SECTIONS.iter().zip(contents).map(|((id, name, icon), html)| Section { id, name, icon, html });
    let (menu, body) = sections(list.collect());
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
        Section { id: "style", name: "Style", icon: "", html: style_section(config) },
    ]);
    format!(
        r#"{BRAND}<nav>{menu}</nav><div class="rubriques">{body}</div><footer><button class="btn large" data-a="ici:settings">Tous les réglages</button></footer>"#
    )
}

/// Assistant de démarrage. Les cartes sont celles des réglages : tout s'y retrouve ensuite.
pub fn welcome(store: &Store, facts: &Facts) -> String {
    let config = &store.config;
    let engines: Vec<(&str, &str)> = config.engines.iter().take(6).map(|e| (e.id.as_str(), e.name.as_str())).collect();
    let steps = [
        (
            "Apparence",
            card("Un style de départ", "", &format!(r#"<div class="modules">{}</div>"#, module_grid(config)))
                + &mode_card(config)
                + &card("Langue", "", &language(config)),
        ),
        (
            "Recherche",
            card("Moteur de recherche", "", &choice("Par défaut", "", "engine", &nav::engine(config).id, &engines)),
        ),
        ("Import", import_card(facts)),
        (
            "Nouvel onglet",
            card(
                "Votre page",
                "Chaque widget se déplace et se règle ensuite avec le bouton en bas à droite de la page.",
                &format!(
                    r#"<div class="outils">{}</div>"#,
                    PRESETS
                        .iter()
                        .map(|(id, name)| format!(
                            r#"<button class="jeton" data-a="disposition" data-v="{id}">{name}</button>"#
                        ))
                        .collect::<String>()
                ),
            ),
        ),
        (
            "Vie privée",
            card(
                "Protection",
                "",
                &(setting("Bloquer les traqueurs connus", "", &check("block_trackers", config.block_trackers))
                    + &setting("Toujours en HTTPS", "", &check("https_only", config.https_only))
                    + &setting(
                        "Suggestions de Google",
                        "Ce que vous tapez lui est envoyé au fil de la frappe.",
                        &check("web_suggest", config.web_suggest),
                    )),
            ),
        ),
        (
            "Téléchargements",
            card(
                "Prism",
                if facts.prism {
                    "Prism est ouvert sur cet ordinateur."
                } else {
                    "Prism n’a pas été trouvé. Ce réglage servira si vous l’installez."
                },
                &setting("Lui confier les téléchargements", "", &check("prism", config.prism)),
            ),
        ),
    ];
    let count = steps.len();
    let mut out = format!(r#"{BRAND}<div class="etapes" data-etapes="{count}">"#);
    for (n, (name, html)) in steps.into_iter().enumerate() {
        _ = write!(
            out,
            r#"<section data-etape="{n}" aria-label="{name}" hidden><p class="rang">Étape {} sur {count}</p><h1>{name}</h1>{html}</section>"#,
            n + 1
        );
    }
    out + r#"</div><div class="actions pied-etapes"><button class="btn" data-a="bienvenue-fin">Passer</button><span class="vide"></span><button class="btn" data-pas="-1">Retour</button><button class="btn fort" data-pas="1">Continuer</button></div>"#
}

/// `shown` : compte dont le mot de passe est affiché en clair.
pub fn passwords(vault: &Result<Vault, String>, shown: u32) -> String {
    let mut out = page_head("passwords");
    let vault = match vault {
        Ok(vault) => vault,
        Err(error) => return out + &card("Coffre fermé", &esc(error), ""),
    };
    _ = write!(
        out,
        r#"<p class="note">Chiffrés sur cet ordinateur. La clé est gardée par {KEEPER}. Sur un site connu, le bouton clé de la barre d’adresse remplit le formulaire : rien n’est rempli sans votre clic.</p>"#
    );
    out += &card(
        "Ajouter",
        "",
        r#"<div class="formulaire"><input id="mdp-site" class="champ" placeholder="https://exemple.fr" aria-label="Site" spellcheck="false"><input id="mdp-nom" class="champ" placeholder="Identifiant" aria-label="Identifiant" autocomplete="off" spellcheck="false"><input id="mdp-mot" type="password" class="champ" placeholder="Mot de passe" aria-label="Mot de passe" autocomplete="new-password"><button class="btn fort" data-a="mdp-plus" data-lit="mdp-site mdp-nom mdp-mot" data-vider>Ajouter</button></div><p id="retour-mdp" role="status"></p><div class="actions"><button class="btn" data-a="mdp-importer">Importer depuis un autre navigateur…</button></div>"#,
    );
    if vault.logins.is_empty() {
        return out;
    }
    out += r#"<input id="filtre-liste" type="search" class="champ" placeholder="Chercher un compte" aria-label="Chercher un compte"><div class="liste">"#;
    for login in &vault.logins {
        let id = login.id;
        let secret = if shown == id { esc(&login.password) } else { "••••••••".into() };
        let button = |act: &str, image: &str, label: &str| {
            format!(
                r#"<button class="ico" data-a="{act}" data-id="{id}" title="{label}" aria-label="{label}">{}</button>"#,
                icon(image)
            )
        };
        _ = write!(
            out,
            r#"<div class="element compte"><button class="lien" data-a="ouvrir" data-v="{}"><span class="titre coupe">{}</span><span class="adresse coupe">{}</span></button><code>{secret}</code>{}{}<button class="ico" data-a="mdp-moins" data-id="{id}" data-sur="Oui ?" title="Supprimer" aria-label="Supprimer">{}</button></div>"#,
            esc(&login.site),
            esc(nav::host(&login.site)),
            esc(&login.user),
            button("mdp-voir", "info", if shown == id { "Masquer" } else { "Afficher" }),
            button("mdp-copier", "copie", "Copier le mot de passe"),
            icon("x"),
        );
    }
    out + "</div>"
}
