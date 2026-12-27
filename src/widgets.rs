//! Widgets de la page Nouvel onglet : modèle, dispositions et rendu.
//!
//! La page est une grille de [`COLS`] × [`ROWS`] cases. Le déplacement se fait dans `assets/accueil.js` ;
//! ici, tout ce qui en revient est borné.

use crate::{
    ambiance, diag,
    focus::{self, Focus},
    homes,
    meteo::Weather,
    nav,
    rss::Feed,
    store::{Config, Link, Store, free_id, rgb},
    view::{esc, icon, letter, size},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write,
};

pub const COLS: i32 = 24;
pub const ROWS: i32 = 16;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Widget {
    pub id: u32,
    pub kind: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Masqué sans être supprimé : ses réglages sont gardés.
    pub off: bool,
    pub opt: BTreeMap<String, String>,
}

/// Disposition enregistrée sous un nom.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub name: String,
    pub widgets: Vec<Widget>,
}

pub enum Field {
    /// Texte d'une ligne, avec son exemple.
    Text(&'static str),
    Lines(&'static str),
    Range(u32, u32, &'static str),
    Choice(&'static [(&'static str, &'static str)]),
    Color,
}

pub struct Opt {
    pub key: &'static str,
    pub name: &'static str,
    pub default: &'static str,
    pub field: Field,
}

const fn opt(key: &'static str, name: &'static str, default: &'static str, field: Field) -> Opt {
    Opt { key, name, default, field }
}

const YES_NO: Field = Field::Choice(&[("oui", "Oui"), ("non", "Non")]);

/// Réglages communs à tous les widgets.
pub const COMMON: [Opt; 5] = [
    opt("echelle", "Taille", "100", Field::Range(50, 220, " %")),
    opt("matiere", "Fond", "", Field::Choice(&[("rien", "Aucun"), ("verre", "Verre"), ("carte", "Carte")])),
    opt("aligne", "Alignement", "", Field::Choice(&[("gauche", "Gauche"), ("centre", "Centre"), ("droite", "Droite")])),
    opt("teinte", "Couleur du texte", "auto", Field::Choice(&[("auto", "Automatique"), ("perso", "Choisie")])),
    opt("encre", "Couleur choisie", "#ffffff", Field::Color),
];

pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// Taille d'origine, en cases.
    size: (i32, i32),
    matter: &'static str,
    align: &'static str,
    pub opts: &'static [Opt],
}

#[rustfmt::skip]
pub const KINDS: [Kind; 20] = [
    Kind { id: "horloge", name: "Horloge", about: "L’heure de votre ordinateur, avec la date.", size: (12, 4), matter: "rien", align: "centre", opts: &[
        opt("forme", "Affichage", "chiffres", Field::Choice(&[("chiffres", "Chiffres"), ("aiguilles", "Aiguilles")])),
        opt("format", "Heures", "24", Field::Choice(&[("24", "24 h"), ("12", "12 h")])),
        opt("secondes", "Secondes", "non", YES_NO),
        opt("date", "Date dessous", "oui", YES_NO),
        opt("fuseau", "Fuseau horaire", "", Field::Text("vide : le vôtre ; ex. Asia/Tokyo")) ] },
    Kind { id: "date", name: "Date", about: "Le jour, seul.", size: (8, 2), matter: "rien", align: "centre", opts: &[
        opt("format", "Forme", "longue", Field::Choice(&[("longue", "lundi 4 mai"), ("complete", "lundi 4 mai 2026"), ("courte", "04/05/2026")])) ] },
    Kind { id: "recherche", name: "Recherche", about: "Avec le moteur choisi dans les réglages.", size: (10, 2), matter: "rien", align: "centre", opts: &[] },
    Kind { id: "raccourcis", name: "Raccourcis", about: "Vos sites, ajoutés un par un avec « + ».", size: (14, 4), matter: "rien", align: "centre", opts: &[
        opt("noms", "Afficher les noms", "oui", YES_NO) ] },
    Kind { id: "favoris", name: "Favoris", about: "Vos favoris, ou un seul de leurs dossiers.", size: (6, 6), matter: "verre", align: "gauche", opts: &[
        opt("dossier", "Dossier", "", Field::Text("vide : la barre de favoris")) ] },
    Kind { id: "meteo", name: "Météo", about: "Températures d’Open-Meteo. Seul le nom de la ville est envoyé.", size: (6, 4), matter: "verre", align: "gauche", opts: &[
        opt("ville", "Ville", "", Field::Text("ex. Lyon")),
        opt("unite", "Unité", "c", Field::Choice(&[("c", "°C"), ("f", "°F")])),
        opt("jours", "Jours à venir", "3", Field::Range(0, 6, "")) ] },
    Kind { id: "message", name: "Message", about: "Une phrase à vous. Plusieurs lignes : une par jour.", size: (10, 2), matter: "rien", align: "centre", opts: &[
        opt("texte", "Messages", "Bonne journée.", Field::Lines("Un message par ligne")),
        opt("ordre", "Changer", "jour", Field::Choice(&[("jour", "Chaque jour"), ("onglet", "Chaque onglet")])) ] },
    Kind { id: "pomodoro", name: "Pomodoro", about: "Séances de travail et pauses. Le compte continue onglet fermé.", size: (6, 5), matter: "verre", align: "centre", opts: &[
        opt("travail", "Travail", "25", Field::Range(1, 120, " min")),
        opt("pause", "Pause", "5", Field::Range(1, 60, " min")),
        opt("longue", "Longue pause", "15", Field::Range(1, 90, " min")),
        opt("cycle", "Séances avant elle", "4", Field::Range(2, 10, "")),
        opt("suite", "Enchaîner tout seul", "non", YES_NO) ] },
    Kind { id: "minuteur", name: "Minuteur", about: "Un compte à rebours de la durée voulue.", size: (6, 4), matter: "verre", align: "centre", opts: &[
        opt("duree", "Durée", "10", Field::Range(1, 240, " min")) ] },
    Kind { id: "taches", name: "Tâches", about: "Votre liste, partagée par tous les onglets.", size: (6, 7), matter: "verre", align: "gauche", opts: &[] },
    Kind { id: "suivi", name: "Suivi", about: "Temps de travail et séances des sept derniers jours.", size: (7, 5), matter: "verre", align: "gauche", opts: &[
        opt("objectif", "Objectif par jour", "120", Field::Range(0, 600, " min")) ] },
    Kind { id: "ambiance", name: "Ambiance", about: "Pluie, feu, vagues… plusieurs sons à la fois.", size: (7, 7), matter: "verre", align: "gauche", opts: &[] },
    Kind { id: "notes", name: "Notes", about: "Un bloc-notes, gardé sur cet ordinateur.", size: (6, 5), matter: "verre", align: "gauche", opts: &[] },
    Kind { id: "calendrier", name: "Calendrier", about: "Le mois, et vos dates à retenir.", size: (6, 8), matter: "verre", align: "gauche", opts: &[
        opt("agenda", "Agenda dessous", "oui", YES_NO) ] },
    Kind { id: "flux", name: "Flux", about: "Les derniers articles d’un site, par son flux RSS ou Atom.", size: (7, 7), matter: "verre", align: "gauche", opts: &[
        opt("adresse", "Adresse du flux", "", Field::Text("ex. https://site.fr/rss.xml")),
        opt("nombre", "Articles", "8", Field::Range(1, 20, "")) ] },
    Kind { id: "fichiers", name: "Téléchargements", about: "Ce qui arrive, puis les derniers fichiers reçus.", size: (6, 5), matter: "verre", align: "gauche", opts: &[] },
    Kind { id: "batterie", name: "Batterie", about: "Charge et autonomie de l’ordinateur.", size: (5, 4), matter: "verre", align: "centre", opts: &[] },
    Kind { id: "systeme", name: "Système", about: "Mémoire et processeur utilisés par Ferrox.", size: (5, 4), matter: "verre", align: "gauche", opts: &[] },
    Kind { id: "temps", name: "Temps passé", about: "Minutes par site, aujourd’hui. Compté sur cet ordinateur seulement, et seulement si ce widget est présent.", size: (6, 5), matter: "verre", align: "gauche", opts: &[] },
    Kind { id: "lien", name: "Grand bouton", about: "Un site à vous, en grand.", size: (4, 3), matter: "carte", align: "centre", opts: &[
        opt("nom", "Nom", "Mon site", Field::Text("ex. Courrier")),
        opt("adresse", "Adresse", "", Field::Text("ex. mail.exemple.fr")) ] },
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

impl Widget {
    fn new(id: u32, kind: &str, x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { id, kind: kind.into(), x, y, w, h, ..Self::default() }
    }

    fn info(&self) -> &'static Kind {
        kind(&self.kind).unwrap_or(&KINDS[0])
    }

    pub fn options(&self) -> impl Iterator<Item = &'static Opt> {
        self.info().opts.iter().chain(&COMMON)
    }

    pub fn get(&self, key: &str) -> &str {
        if let Some(value) = self.opt.get(key) {
            return value;
        }
        match key {
            "matiere" => self.info().matter,
            "aligne" => self.info().align,
            _ => self.options().find(|o| o.key == key).map_or("", |o| o.default),
        }
    }

    pub fn number(&self, key: &str) -> u32 {
        self.get(key).parse().unwrap_or(0)
    }

    /// Valeur venue de la page : refusée si l'option ou la valeur n'existe pas.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let Some(option) = self.options().find(|o| o.key == key) else { return false };
        let value = match option.field {
            Field::Text(_) => value.trim().chars().take(80).collect(),
            Field::Lines(_) => value.chars().take(4000).collect(),
            Field::Range(min, max, _) => match value.parse::<u32>() {
                Ok(n) => n.clamp(min, max).to_string(),
                Err(_) => return false,
            },
            Field::Choice(list) if list.iter().any(|c| c.0 == value) => value.to_owned(),
            Field::Color if rgb(value).is_some() => value.to_owned(),
            _ => return false,
        };
        self.opt.insert(key.into(), value);
        true
    }

    /// Reste dans la page, jamais plus petit que deux cases sur une.
    pub fn place(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.w = w.clamp(2, COLS);
        self.h = h.clamp(1, ROWS);
        self.x = x.clamp(0, COLS - self.w);
        self.y = y.clamp(0, ROWS - self.h);
    }
}

/// Dispositions fournies.
pub const PRESETS: [(&str, &str); 7] = [
    ("ferrox", "Ferrox"),
    ("minimal", "Minimale"),
    ("travail", "Travail"),
    ("detente", "Détente"),
    ("tableau", "Tableau de bord"),
    ("jeux", "Jeux"),
    ("multimedia", "Multimédia"),
];

pub fn preset(id: &str) -> Vec<Widget> {
    let list: &[(&str, i32, i32, i32, i32)] = match id {
        "minimal" => &[("horloge", 6, 4, 12, 4), ("recherche", 7, 9, 10, 2)],
        "travail" => &[
            ("horloge", 7, 1, 10, 4),
            ("recherche", 7, 5, 10, 2),
            ("raccourcis", 7, 8, 10, 5),
            ("pomodoro", 1, 1, 5, 6),
            ("suivi", 1, 8, 5, 6),
            ("taches", 18, 1, 5, 13),
        ],
        "detente" => {
            &[("horloge", 6, 3, 12, 4), ("message", 6, 8, 12, 2), ("recherche", 7, 11, 10, 2), ("ambiance", 1, 7, 5, 8)]
        }
        "tableau" => &[
            ("horloge", 7, 1, 10, 4),
            ("recherche", 7, 5, 10, 2),
            ("raccourcis", 7, 8, 10, 6),
            ("meteo", 1, 1, 5, 5),
            ("notes", 1, 7, 5, 7),
            ("favoris", 18, 1, 5, 6),
            ("taches", 18, 8, 5, 6),
        ],
        "jeux" => &[
            ("horloge", 1, 1, 8, 3),
            ("recherche", 1, 5, 9, 2),
            ("raccourcis", 1, 8, 13, 7),
            ("favoris", 18, 1, 5, 8),
            ("ambiance", 18, 10, 5, 5),
        ],
        "multimedia" => &[
            ("horloge", 6, 1, 12, 3),
            ("recherche", 7, 5, 10, 2),
            ("raccourcis", 5, 8, 14, 7),
            ("ambiance", 1, 1, 4, 9),
            ("meteo", 19, 1, 4, 5),
        ],
        _ => &[("horloge", 6, 2, 12, 4), ("recherche", 7, 7, 10, 2), ("raccourcis", 5, 10, 14, 5)],
    };
    list.iter().zip(1..).map(|(&(kind, x, y, w, h), id)| Widget::new(id, kind, x, y, w, h)).collect()
}

/// Ajoute un widget à la première place libre, ou au centre si la page est pleine. Rend son numéro.
pub fn add(config: &mut Config, id: &str) -> Option<u32> {
    let (w, h) = kind(id)?.size;
    let free = |x: i32, y: i32| {
        config
            .widgets
            .iter()
            .filter(|o| !o.off)
            .all(|o| x + w <= o.x || o.x + o.w <= x || y + h <= o.y || o.y + o.h <= y)
    };
    let spots = (0..=ROWS - h).flat_map(|y| (0..=COLS - w).map(move |x| (x, y)));
    let (x, y) = spots.into_iter().find(|&(x, y)| free(x, y)).unwrap_or(((COLS - w) / 2, (ROWS - h) / 2));
    let ids: Vec<String> = config.widgets.iter().map(|w| w.id.to_string()).collect();
    let number = free_id(ids.iter().map(String::as_str)).parse().ok()?;
    config.widgets.push(Widget::new(number, id, x, y, w, h));
    Some(number)
}

/// Disposition reçue d'un fichier : rien d'inconnu, rien hors de la page.
pub fn clean(list: &mut Vec<Widget>) {
    list.retain(|w| kind(&w.kind).is_some());
    list.truncate(60);
    let mut seen = HashSet::new();
    for widget in list {
        // Un minuteur en cours désigne son widget par ce numéro : ne le changer qu'en cas de doublon.
        while widget.id == 0 || !seen.insert(widget.id) {
            widget.id = widget.id.wrapping_add(1);
        }
        let (x, y, w, h) = (widget.x, widget.y, widget.w, widget.h);
        widget.place(x, y, w, h);
        for (key, value) in std::mem::take(&mut widget.opt) {
            widget.set(&key, &value);
        }
    }
}

// ---------------------------------------------------------------- rendu

/// Ce que les widgets montrent et qui n'est pas dans les données enregistrées.
#[derive(Default)]
pub struct Live {
    pub weather: HashMap<String, Weather>,
    pub playing: bool,
    /// Fin de la minuterie des ambiances (secondes Unix).
    pub sound_end: u64,
    /// Flux lus, par adresse.
    pub feeds: HashMap<String, Feed>,
    /// Téléchargements en cours : nom, avancement en pour cent.
    pub downloads: Vec<(String, i32)>,
    /// Mémoire en octets, processeur en pour cent, processus, onglets éveillés, onglets.
    pub system: Option<(i64, f64, usize, usize, usize)>,
    /// Jour local, compté depuis 1970.
    pub day: u32,
}

pub fn page(store: &Store, live: &Live, private: bool) -> String {
    let config = &store.config;
    let mut out = String::new();
    if private {
        out += r#"<section class="widget w-prive a-centre" data-w="0" data-case="4 13 16 2" style="grid-area:14/5/span 2/span 16;--echelle:1"><p><b>Onglet privé.</b> L’historique et les cookies de cet onglet ne sont pas conservés. Votre fournisseur d’accès et les sites visités voient toujours votre navigation.</p></section>"#;
    }
    for widget in config.widgets.iter().filter(|w| !w.off) {
        if private && !["horloge", "date", "recherche", "message"].contains(&widget.kind.as_str()) {
            continue; // un onglet privé ne montre rien de personnel
        }
        let ink =
            if widget.get("teinte") == "perso" { format!("--encre:{};", widget.get("encre")) } else { String::new() };
        _ = write!(
            out,
            r#"<section class="widget w-{} m-{} a-{}{}" data-w="{}" data-case="{} {} {} {}" aria-label="{}" style="grid-area:{}/{}/span {}/span {};--echelle:{};{ink}">{}</section>"#,
            widget.kind,
            widget.get("matiere"),
            widget.get("aligne"),
            if ink.is_empty() { "" } else { " encre" },
            widget.id,
            widget.x,
            widget.y,
            widget.w,
            widget.h,
            widget.info().name,
            widget.y + 1,
            widget.x + 1,
            widget.h,
            widget.w,
            f64::from(widget.number("echelle")) / 100.0,
            content(widget, store, live, private),
        );
    }
    if !private {
        out += &homes::dock(config);
    }
    out
}

fn content(widget: &Widget, store: &Store, live: &Live, private: bool) -> String {
    let config = &store.config;
    match widget.kind.as_str() {
        "horloge" => clock(widget),
        "date" => format!(r#"<div class="jour" data-date="{}"></div>"#, widget.get("format")),
        "recherche" => search(config, private),
        "raccourcis" => tiles(widget, config),
        "favoris" => marks(widget, store),
        "meteo" => weather(widget, live),
        "message" => {
            let lines: String = widget
                .get("texte")
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| format!("<p>{}</p>", esc(l)))
                .collect();
            format!(r#"<div class="messages" data-ordre="{}">{lines}</div>"#, widget.get("ordre"))
        }
        "pomodoro" | "minuteur" => focus::timer(widget, &store.focus),
        "taches" => focus::tasks(&store.focus),
        "suivi" => focus::stats(widget, &store.focus),
        "ambiance" => ambiance::player(config, live),
        "notes" => notes(&store.focus),
        "calendrier" => focus::calendar(widget, &store.focus),
        "flux" => feed(widget, live),
        "fichiers" => files(store, live),
        "batterie" => {
            format!(r#"<h3>Batterie</h3><div class="batterie">{}<b>…</b><span></span></div>"#, icon("batterie"))
        }
        "systeme" => system(live),
        "temps" => time(store, live),
        "lien" => {
            let (name, url) = (esc(widget.get("nom")), esc(widget.get("adresse")));
            format!(
                r#"<button class="grand" data-a="ouvrir-ici" data-m="ouvrir-fond" data-v="{url}"{}>{name}</button>"#,
                if url.is_empty() { " disabled" } else { "" }
            )
        }
        _ => String::new(),
    }
}

fn feed(widget: &Widget, live: &Live) -> String {
    let url = widget.get("adresse");
    if url.is_empty() {
        return format!(
            r#"<h3>Flux</h3><input class="champ" data-c="widget:{}:adresse" placeholder="Adresse du flux RSS" aria-label="Adresse du flux RSS" maxlength="300">"#,
            widget.id
        );
    }
    let Some(feed) = live.feeds.get(url) else {
        return format!(r#"<h3>{}</h3><p class="vide-note">Lecture en cours…</p>"#, esc(nav::host(url)));
    };
    if !feed.error.is_empty() {
        return format!(
            r#"<h3>{}</h3><p class="vide-note">{}</p><button class="btn" data-a="flux">Réessayer</button>"#,
            esc(nav::host(url)),
            esc(&feed.error)
        );
    }
    let name = if feed.title.is_empty() { nav::host(url) } else { &feed.title };
    let mut out = format!(r#"<h3 class="coupe">{}</h3><div class="defile">"#, esc(name));
    for (title, url) in feed.items.iter().take(widget.number("nombre") as usize) {
        _ = write!(
            out,
            r#"<button class="rang article" data-a="ouvrir-ici" data-m="ouvrir-fond" data-v="{0}" title="{0}">{1}</button>"#,
            esc(url),
            esc(title)
        );
    }
    out + "</div>"
}

fn files(store: &Store, live: &Live) -> String {
    let mut out = String::from(r#"<h3>Téléchargements</h3><div class="defile">"#);
    for (name, percent) in &live.downloads {
        _ = write!(
            out,
            r#"<button class="rang" data-a="page:downloads"><span class="coupe">{}</span><progress max="100" value="{percent}"></progress></button>"#,
            esc(name)
        );
    }
    for file in store.downloads.iter().rev().filter(|f| !f.failed).take(10) {
        let name = file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        _ = write!(
            out,
            r#"<button class="rang" data-a="page:downloads" title="{0}"><span class="coupe">{0}</span><small>{1}</small></button>"#,
            esc(&name),
            size(file.size)
        );
    }
    if live.downloads.is_empty() && store.downloads.is_empty() {
        out += r#"<p class="vide-note">Aucun téléchargement.</p>"#;
    }
    out + "</div>"
}

fn system(live: &Live) -> String {
    let Some((memory, cpu, processes, awake, tabs)) = live.system else {
        return r#"<h3>Système</h3><p class="vide-note">Mesure en cours…</p>"#.into();
    };
    format!(
        r#"<h3>Système</h3><button class="mesures" data-a="page:tableau" title="Ouvrir le tableau de bord"><span>Mémoire<b>{}</b></span><span>Processeur<b>{cpu:.0} %</b></span><span>Processus<b>{processes}</b></span><span>Onglets éveillés<b>{awake} sur {tabs}</b></span></button>"#,
        size(memory)
    )
}

fn time(store: &Store, live: &Live) -> String {
    let list = diag::spent(store, live.day);
    let total: u32 = list.iter().map(|(_, minutes)| minutes).sum();
    let mut out =
        format!(r#"<h3>Temps passé<small>{} aujourd’hui</small></h3><div class="defile">"#, focus::length(total));
    let most = list.first().map_or(1, |(_, minutes)| (*minutes).max(1));
    for (site, minutes) in list.into_iter().take(12) {
        _ = write!(
            out,
            r#"<div class="rang"><span class="coupe">{}</span><progress max="{most}" value="{minutes}"></progress><small>{}</small></div>"#,
            esc(site),
            focus::length(minutes)
        );
    }
    if total == 0 {
        out += r#"<p class="vide-note">Rien encore aujourd’hui.</p>"#;
    }
    out + "</div>"
}

fn clock(widget: &Widget) -> String {
    let date = if widget.get("date") == "oui" { r#"<div class="jour" data-date="longue"></div>"# } else { "" };
    let zone = esc(widget.get("fuseau"));
    if widget.get("forme") == "aiguilles" {
        let marks: String = (0..12)
            .map(|n| {
                format!(
                    r#"<path class="trait" d="M50 6v{}" transform="rotate({} 50 50)"/>"#,
                    if n % 3 == 0 { 8 } else { 4 },
                    n * 30
                )
            })
            .collect();
        let second = if widget.get("secondes") == "oui" { r#"<path class="s" d="M50 56V12"/>"# } else { "" };
        return format!(
            r#"<svg class="cadran" viewBox="0 0 100 100" data-heure="aiguilles" data-fuseau="{zone}" role="img" aria-label="Horloge"><circle cx="50" cy="50" r="48"/>{marks}<path class="h" d="M50 54V27"/><path class="m" d="M50 56V15"/>{second}</svg>{date}"#
        );
    }
    format!(
        r#"<div class="heure" data-heure="{}" data-secondes="{}" data-fuseau="{zone}"></div>{date}"#,
        widget.get("format"),
        widget.get("secondes"),
    )
}

fn search(config: &Config, private: bool) -> String {
    format!(
        r#"<div class="chercher"><label class="recherche"><input id="chercher" spellcheck="false" data-i="{}" data-touches="aller" placeholder="Rechercher avec {}" aria-label="Rechercher" autocomplete="off"><button class="ico" data-a="aller" data-lit="chercher" aria-label="Rechercher" title="Rechercher">{}</button></label><div id="propositions"></div></div>"#,
        if private { "" } else { "chercher" },
        esc(&nav::engine(config).name),
        icon("search"),
    )
}

fn tiles(widget: &Widget, config: &Config) -> String {
    let mut out = String::from(r#"<div class="raccourcis">"#);
    let names = widget.get("noms") == "oui";
    for link in &config.shortcuts {
        let (url, name) = (esc(&link.url), esc(&link.title));
        // Icône demandée au site lui-même ; sans réponse, l'initiale reste.
        let site = link.url.split('/').take(3).collect::<Vec<_>>().join("/");
        let label = if names { format!(r#"<span class="coupe">{name}</span>"#) } else { String::new() };
        _ = write!(
            out,
            r#"<div class="raccourci"><button data-a="ouvrir-ici" data-m="ouvrir-fond" data-v="{url}" title="{name}" aria-label="{name}"><span class="logo">{}<img src="{}/favicon.ico" alt="" referrerpolicy="no-referrer" draggable="false"></span>{label}</button><button class="x" data-a="raccourci-moins" data-v="{url}" aria-label="Retirer {name}" title="Retirer">{}</button></div>"#,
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

fn marks(widget: &Widget, store: &Store) -> String {
    let folder = widget.get("dossier");
    let list: Vec<&Link> = store.bookmarks.iter().filter(|b| b.folder.eq_ignore_ascii_case(folder)).take(100).collect();
    let title = if folder.is_empty() { "Favoris" } else { folder };
    let mut out = format!(r#"<h3>{}</h3><div class="defile">"#, esc(title));
    if list.is_empty() {
        out += r#"<p class="vide-note">Aucun favori ici.</p>"#;
    }
    for link in list {
        let name = if link.title.is_empty() { nav::short(&link.url) } else { &link.title };
        _ = write!(
            out,
            r#"<button class="rang" data-a="ouvrir-ici" data-m="ouvrir-fond" data-v="{url}" title="{url}">{}<span class="coupe">{}</span></button>"#,
            letter(link),
            esc(name),
            url = esc(&link.url),
        );
    }
    out + "</div>"
}

fn weather(widget: &Widget, live: &Live) -> String {
    let city = widget.get("ville");
    if city.is_empty() {
        return format!(
            r#"<h3>Météo</h3><input class="champ" data-c="widget:{}:ville" placeholder="Votre ville" aria-label="Votre ville" maxlength="80">"#,
            widget.id
        );
    }
    let Some(w) = live.weather.get(city) else {
        return format!(r#"<h3>{}</h3><p class="vide-note">Relevé en cours…</p>"#, esc(city));
    };
    if let Some(error) = &w.error {
        return format!(
            r#"<h3>{}</h3><p class="vide-note">{}</p><button class="btn" data-a="meteo">Réessayer</button>"#,
            esc(city),
            esc(error)
        );
    }
    let degrees = |c: f64| {
        let value = if widget.get("unite") == "f" { c * 1.8 + 32.0 } else { c };
        // « -0° » n'existe pas.
        format!("{:.0}°", if value.round() == 0.0 { 0.0 } else { value })
    };
    let (picture, sky) = w.sky(w.code);
    let days: String = w
        .days
        .iter()
        .take(widget.number("jours") as usize)
        .map(|d| {
            format!(
                r#"<li><span data-jour="{}"></span>{}<b>{}</b><span>{}</span></li>"#,
                esc(&d.date),
                icon(w.sky(d.code).0),
                degrees(d.max),
                degrees(d.min)
            )
        })
        .collect();
    format!(
        r#"<h3 class="coupe">{}</h3><div class="ciel">{}<b>{}</b><span>{sky}<br>Ressenti {}</span></div><ul class="jours">{days}</ul>"#,
        esc(&w.place),
        icon(picture),
        degrees(w.now),
        degrees(w.feels),
    )
}

fn notes(focus: &Focus) -> String {
    format!(
        r#"<h3>Notes</h3><textarea id="notes" data-i="notes" aria-label="Notes" placeholder="Écrivez ici…" maxlength="20000">{}</textarea>"#,
        esc(&focus.notes)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_stay_on_the_page() {
        let mut widget = Widget::new(1, "horloge", 0, 0, 4, 4);
        widget.place(-5, 99, 200, 0);
        assert_eq!((widget.x, widget.y, widget.w, widget.h), (0, ROWS - 1, COLS, 1));
        assert!(widget.set("echelle", "9999") && widget.get("echelle") == "220");
        assert!(!widget.set("encre", "red;}") && !widget.set("forme", "x") && !widget.set("inconnue", "x"));
        for (id, _) in PRESETS {
            let list = preset(id);
            let mut copy = list.clone();
            clean(&mut copy);
            assert_eq!(list, copy, "{id}");
            for (i, a) in list.iter().enumerate() {
                for b in &list[i + 1..] {
                    let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                    assert!(apart, "{id} : {} et {} se chevauchent", a.kind, b.kind);
                }
            }
        }
    }

    #[test]
    fn added_widgets_take_a_free_spot() {
        let mut config = Config { widgets: preset("minimal"), ..Config::default() };
        assert_eq!(add(&mut config, "meteo"), Some(3));
        assert_eq!((config.widgets[2].x, config.widgets[2].y), (0, 0));
        assert_eq!(add(&mut config, "piege"), None);
        config.widgets.remove(0);
        assert_eq!(add(&mut config, "notes"), Some(1));
    }
}
