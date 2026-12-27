//! Données persistantes : réglages, thèmes, historique, favoris, session.

use crate::{
    focus::Focus,
    homes, keys, modules, profiles,
    shield::{Counts, Rule},
    widgets::{self, Layout, Widget},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError, mpsc},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_HISTORY: usize = 20_000;

/// Données du profil de ce processus.
pub fn data_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| profiles::dir(base_dir(), profiles::current()))
}

/// Dossier du profil principal, qui contient aussi les autres (`FERROX_DATA` le déplace, pour les tests).
pub fn base_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = std::env::var_os("FERROX_DATA") {
            return dir.into();
        }
        let env = |key| std::env::var_os(key).map(PathBuf::from);
        let base = if cfg!(target_os = "windows") {
            env("LOCALAPPDATA")
        } else if cfg!(target_os = "macos") {
            env("HOME").map(|home| home.join("Library/Application Support"))
        } else {
            env("XDG_DATA_HOME").or_else(|| env("HOME").map(|home| home.join(".local/share")))
        };
        base.unwrap_or_else(std::env::temp_dir).join("Ferrox")
    })
}

pub fn downloads_dir() -> PathBuf {
    let home = if cfg!(target_os = "windows") { "USERPROFILE" } else { "HOME" };
    std::env::var_os(home).map_or_else(std::env::temp_dir, |home| PathBuf::from(home).join("Downloads"))
}

/// Nom libre dans le dossier de téléchargement : `a.zip`, `a (1).zip`…
pub fn unique_path(dir: &Path, suggested: &str) -> PathBuf {
    let name = Path::new(suggested).file_name().map_or("telechargement".into(), |n| n.to_string_lossy().into_owned());
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name.as_str(), String::new()),
    };
    (0u32..)
        .map(|n| dir.join(if n == 0 { name.clone() } else { format!("{stem} ({n}){ext}") }))
        .find(|path| !path.exists() && !path.with_extension("crdownload").exists())
        .expect("suite infinie")
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Couleurs d'un thème ; toutes les autres nuances sont dérivées en CSS.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub frame: String,
    pub bar: String,
    pub field: String,
    pub text: String,
    pub accent: String,
}

impl Theme {
    fn new(id: &str, name: &str, [frame, bar, field, text, accent]: [&str; 5]) -> Self {
        let s = String::from;
        Self {
            id: s(id),
            name: s(name),
            frame: s(frame),
            bar: s(bar),
            field: s(field),
            text: s(text),
            accent: s(accent),
        }
    }

    pub fn builtin() -> &'static [Theme] {
        static THEMES: OnceLock<Vec<Theme>> = OnceLock::new();
        THEMES.get_or_init(|| {
            vec![
                Theme::new("ferrox", "Ferrox", ["#170f0a", "#241a12", "#33281f", "#fff5e9", "#d66c46"]),
                Theme::new("papier", "Papier", ["#dcd7cc", "#f4f1ea", "#ffffff", "#2b2822", "#a63d2f"]),
                Theme::new("givre", "Givre", ["#cfd9e2", "#eef3f7", "#ffffff", "#1d2a36", "#1f6fb2"]),
                Theme::new("nord", "Nord", ["#242933", "#2e3440", "#3b4252", "#e5e9f0", "#88c0d0"]),
                Theme::new("dracula", "Dracula", ["#1e1f29", "#282a36", "#383a4c", "#f8f8f2", "#bd93f9"]),
                Theme::new("gruvbox", "Gruvbox", ["#1d2021", "#282828", "#3c3836", "#ebdbb2", "#fabd2f"]),
                Theme::new("solarized", "Solarized", ["#e4ddc8", "#fdf6e3", "#eee8d5", "#2b3d44", "#2076ba"]),
                Theme::new("rosepine", "Rosé Pine", ["#191724", "#1f1d2e", "#2a273f", "#e0def4", "#ebbcba"]),
                Theme::new("mousse", "Mousse", ["#141b17", "#1c2620", "#28352d", "#dde8df", "#8fce6a"]),
                Theme::new("ocean", "Abysse", ["#0b1622", "#11202f", "#1b3044", "#d7e6f2", "#35c4b5"]),
                Theme::new("verre", "Verre", ["#141a33", "#1f2747", "#333d66", "#ffffff", "#7cc4ff"]),
                Theme::new("linear", "Linear", ["#08090a", "#101113", "#1b1c1f", "#f7f8f8", "#7c86f0"]),
                Theme::new("notion", "Notion", ["#f7f6f3", "#ffffff", "#f1f0ee", "#32302c", "#2076c7"]),
                Theme::new("terminal", "Terminal", ["#040704", "#0a0f0a", "#132013", "#b9f6b9", "#3dff70"]),
                Theme::new("neon", "Néon", ["#12061f", "#1b0b2e", "#2d1649", "#f7ebff", "#ff4fae"]),
                Theme::new("material", "Material", ["#ece6f0", "#fef7ff", "#e8def8", "#1d1b20", "#6750a4"]),
                Theme::new("brut", "Brut", ["#ffd84d", "#fff8e1", "#ffffff", "#111111", "#ff5a36"]),
                Theme::new("contraste", "Contraste élevé", ["#000000", "#000000", "#1a1a1a", "#ffffff", "#ffe600"]),
            ]
        })
    }

    pub fn colors_mut(&mut self) -> [(&'static str, &'static str, &mut String); 5] {
        [
            ("frame", "Cadre", &mut self.frame),
            ("bar", "Barre d’outils", &mut self.bar),
            ("field", "Champs", &mut self.field),
            ("text", "Texte", &mut self.text),
            ("accent", "Accent", &mut self.accent),
        ]
    }

    /// Un thème importé finit dans une feuille de style : seules les couleurs `#rrggbb` passent.
    pub fn is_valid(&self) -> bool {
        let mut copy = self.clone();
        !self.name.trim().is_empty() && copy.colors_mut().iter().all(|(_, _, c)| rgb(c).is_some())
    }

    pub fn is_dark(&self) -> bool {
        luminance(&self.bar) < 0.4
    }
}

pub fn rgb(hex: &str) -> Option<[u8; 3]> {
    let hex = hex.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// Luminance relative (WCAG).
pub fn luminance(hex: &str) -> f64 {
    let [r, g, b] = rgb(hex).unwrap_or_default().map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub module: String,
    pub theme: String,
    pub custom_themes: Vec<Theme>,
    /// Suivre le mode clair ou sombre du système, avec un thème pour chacun.
    pub auto_theme: bool,
    pub theme_light: String,
    pub theme_dark: String,
    pub engine: String,
    pub engines: Vec<Engine>,
    /// Avant la 0.5 : un seul moteur ajouté, repris dans `engines`.
    #[serde(skip_serializing)]
    pub(crate) custom_engine: String,
    /// Envoyer la frappe à Google pour compléter la recherche.
    pub web_suggest: bool,
    pub home: String,
    pub side_tabs: bool,
    pub bookmarks_bar: bool,
    /// Boutons de la barre d'outils, dans l'ordre ; « adresse » sépare la gauche de la droite.
    pub toolbar: Vec<String>,
    /// Raccourcis clavier modifiés : action → combinaison, vide pour aucun.
    pub keys: BTreeMap<String, String>,
    #[serde(skip_serializing)]
    pub(crate) home_button: bool,
    pub tab_style: String,
    pub font: String,
    pub font_size: u32,
    pub radius: u32,
    pub density: u32,
    /// Épaisseur des bordures.
    pub border: u32,
    pub animations: bool,
    /// Flou et opacité des surfaces posées sur le fond d'écran.
    pub glass_blur: u32,
    pub glass_opacity: u32,
    pub css: String,
    pub wallpaper: bool,
    pub walls: Vec<Wall>,
    /// Fond affiché.
    pub wall: String,
    /// Changement automatique : « non », « onglet » ou un nombre de minutes.
    pub wall_every: String,
    /// Fonds concernés : « tous », « favoris » ou une collection.
    pub wall_from: String,
    /// Défiler au hasard, sans revoir les derniers fonds.
    pub wall_random: bool,
    /// Collections du matin, de l'après-midi, du soir et de la nuit, si `wall_every` vaut « moments ».
    pub wall_moments: [String; 4],
    /// Fonds affichés avant celui-ci, du plus ancien au plus récent.
    pub wall_past: Vec<String>,
    /// Ramener les images géantes à la 4K à l'import.
    pub wall_shrink: bool,
    pub wall_color: u32,
    pub wall_motion: bool,
    pub wallpaper_dim: u32,
    pub wall_blur: u32,
    pub wall_light: u32,
    #[serde(skip_serializing)]
    pub(crate) wallpaper_video: bool,
    #[serde(skip_serializing)]
    pub(crate) clock: Option<bool>,
    #[serde(skip_serializing)]
    pub(crate) search: Option<bool>,
    #[serde(skip_serializing)]
    pub(crate) tiles: Option<bool>,
    pub widgets: Vec<Widget>,
    pub layouts: Vec<Layout>,
    /// Ambiances : volume de chaque son, volume général, mélanges enregistrés.
    pub sounds: BTreeMap<String, u32>,
    pub sound_volume: u32,
    pub sound_files: Vec<Sound>,
    pub mixes: Vec<Mix>,
    /// Sites fermés pendant une séance de travail, un par ligne.
    pub focus_sites: String,
    pub focus_block: bool,
    /// Raccourcis de la page Nouvel onglet, ajoutés à la main.
    pub shortcuts: Vec<Link>,
    /// Pages d'accueil, vide tant qu'il n'y en a qu'une. Voir [`crate::homes`].
    pub homes: Vec<homes::Home>,
    pub home_id: u32,
    /// Version de l'apparence de base ; absente (0) avant la 0.3.
    #[serde(default)]
    pub look: u32,
    pub restore: bool,
    pub sleep_minutes: u32,
    pub ask_download: bool,
    pub download_dir: String,
    /// Confier les téléchargements à Prism quand il est ouvert.
    pub prism: bool,
    pub native_frame: bool,
    /// Langue de l'interface : `fr` ou `en`.
    pub language: String,
    pub languages: String,
    pub block_trackers: bool,
    pub block_cookies: bool,
    pub https_only: bool,
    pub do_not_track: bool,
    /// Réponses retenues : site → permission → autorisée.
    pub sites: BTreeMap<String, BTreeMap<String, bool>>,
    /// Règles par site : voir [`crate::shield::Rule`].
    pub rules: BTreeMap<String, Rule>,
    /// Sites épinglés dans le panneau de droite, et sa largeur.
    pub panels: Vec<Link>,
    pub panel_width: i32,
    /// Sites autorisés « cette fois » : Chromium doit l'oublier, même après un arrêt brutal.
    pub once: Vec<String>,
    /// Effacer à la fermeture : ce qui raconte la navigation, et les données des sites.
    pub wipe_history: bool,
    pub wipe_data: bool,
    /// Liste de domaines à bloquer en plus, et date de sa dernière lecture.
    pub list_url: String,
    pub list_when: u64,
    /// Ranger les fichiers reçus dans Images, Vidéos, Documents…
    pub sort_downloads: bool,
    /// Extensions installées : dossier → activée.
    pub extensions: BTreeMap<String, bool>,
    /// L'assistant de démarrage a été vu ou passé.
    pub welcomed: bool,
    /// Dernier avertissement sur l'âge du moteur que l'utilisateur a écarté.
    pub engine_seen: u64,
}

/// Moteur de recherche. `key` : mot-clé tapé en tête de la barre d'adresse.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Engine {
    pub id: String,
    pub name: String,
    pub key: String,
    pub url: String,
}

/// Fond d'écran de la bibliothèque ; le fichier est `fonds/<id>`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wall {
    pub id: String,
    pub name: String,
    pub video: bool,
    pub favorite: bool,
    pub album: String,
}

/// Son ajouté par l'utilisateur ; le fichier est `sons/<id>`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mix {
    pub name: String,
    pub sounds: BTreeMap<String, u32>,
}

/// Plus petit numéro libre, pour nommer un fichier ou une entrée.
pub fn free_id<'a>(used: impl Iterator<Item = &'a str> + Clone) -> String {
    (1u32..).map(|n| n.to_string()).find(|id| !used.clone().any(|u| u == id)).expect("suite infinie")
}

impl Default for Config {
    fn default() -> Self {
        Self {
            module: "ferrox".into(),
            theme: "ferrox".into(),
            custom_themes: Vec::new(),
            auto_theme: false,
            theme_light: "papier".into(),
            theme_dark: "ferrox".into(),
            engine: "google".into(),
            engines: crate::nav::builtin_engines(),
            custom_engine: String::new(),
            web_suggest: true,
            home: String::new(),
            side_tabs: false,
            bookmarks_bar: true,
            toolbar: TOOLBAR.map(String::from).into(),
            keys: BTreeMap::new(),
            home_button: false,
            tab_style: "plein".into(),
            font: "Poppins".into(),
            font_size: 13,
            radius: 12,
            density: 1,
            border: 1,
            animations: true,
            glass_blur: 14,
            glass_opacity: 22,
            css: String::new(),
            wallpaper: false,
            walls: Vec::new(),
            wall: String::new(),
            wall_every: "non".into(),
            wall_from: "tous".into(),
            wall_random: false,
            wall_moments: Default::default(),
            wall_past: Vec::new(),
            wall_shrink: true,
            wall_color: 100,
            wall_motion: true,
            wallpaper_dim: 35,
            wall_blur: 0,
            wall_light: 100,
            wallpaper_video: false,
            clock: None,
            search: None,
            tiles: None,
            widgets: widgets::preset("ferrox"),
            layouts: Vec::new(),
            sounds: BTreeMap::new(),
            sound_volume: 70,
            sound_files: Vec::new(),
            mixes: Vec::new(),
            focus_sites: "youtube.com\ninstagram.com\ntiktok.com\nx.com\nfacebook.com\nreddit.com\ntwitch.tv".into(),
            focus_block: false,
            shortcuts: Vec::new(),
            homes: Vec::new(),
            home_id: 0,
            look: LOOK,
            restore: true,
            sleep_minutes: 30,
            ask_download: false,
            download_dir: String::new(),
            prism: false,
            native_frame: false,
            language: "fr".into(),
            languages: "fr-FR, fr, en-US, en".into(),
            block_trackers: true,
            block_cookies: false,
            https_only: false,
            do_not_track: false,
            sites: BTreeMap::new(),
            rules: BTreeMap::new(),
            panels: Vec::new(),
            panel_width: 400,
            once: Vec::new(),
            wipe_history: false,
            wipe_data: false,
            list_url: String::new(),
            list_when: 0,
            sort_downloads: false,
            extensions: BTreeMap::new(),
            welcomed: false,
            engine_seen: 0,
        }
    }
}

const LOOK: u32 = 2;
/// Boutons d'origine de la barre d'outils.
pub const TOOLBAR: [&str; 11] = [
    "precedent",
    "suivant",
    "recharger",
    "adresse",
    "page:downloads",
    "ambiance",
    "page:passwords",
    "page:history",
    "menu-extensions",
    "menu-panneaux",
    "menu",
];

impl Config {
    pub fn theme_named(&self, id: &str) -> Option<&Theme> {
        Theme::builtin().iter().chain(&self.custom_themes).find(|t| t.id == id)
    }

    pub fn current_theme(&self) -> &Theme {
        self.theme_named(&self.theme).unwrap_or(&Theme::builtin()[0])
    }

    /// Reprend les réglages d'une version antérieure. `dir` : là où était le fond unique.
    fn migrate(&mut self, dir: &Path) {
        if self.look == 0 {
            // Apparence d'origine jamais retouchée : elle suit la nouvelle. Sinon, on garde les choix faits.
            if (self.module.as_str(), self.radius, self.font.as_str()) == ("ferrox", 8, "") {
                (self.radius, self.font) = (12, "Poppins".into());
            }
        }
        if self.look < 2 {
            self.welcomed = true;
            for (kind, on) in [("horloge", self.clock), ("recherche", self.search), ("raccourcis", self.tiles)] {
                self.widgets.retain(|w| w.kind != kind || on != Some(false));
            }
            if self.home_button {
                self.toolbar.insert(3, "accueil".into());
            }
            if self.custom_engine.starts_with("https://") && self.custom_engine.contains("%s") {
                let url = std::mem::take(&mut self.custom_engine);
                self.engines.push(Engine {
                    id: "perso".into(),
                    name: "Moteur personnalisé".into(),
                    key: "p".into(),
                    url,
                });
            }
            let moved = fs::create_dir_all(dir.join("fonds"))
                .and_then(|()| fs::rename(dir.join("fond"), dir.join("fonds").join("1")));
            if moved.is_ok() {
                let name = "Mon fond".into();
                self.walls = vec![Wall { id: "1".into(), name, video: self.wallpaper_video, ..Wall::default() }];
                self.wall = "1".into();
            }
        }
        self.look = LOOK;
    }

    /// Remet une partie des réglages à l'état d'origine. Ce que l'utilisateur a apporté reste.
    pub fn reset(&mut self, part: &str) {
        let old = self.clone();
        let new = Config::default();
        match part {
            "apparence" => {
                *self = Config {
                    module: new.module,
                    theme: new.theme,
                    auto_theme: new.auto_theme,
                    theme_light: new.theme_light,
                    theme_dark: new.theme_dark,
                    side_tabs: new.side_tabs,
                    bookmarks_bar: new.bookmarks_bar,
                    toolbar: new.toolbar,
                    tab_style: new.tab_style,
                    font: new.font,
                    font_size: new.font_size,
                    radius: new.radius,
                    density: new.density,
                    border: new.border,
                    animations: new.animations,
                    glass_blur: new.glass_blur,
                    glass_opacity: new.glass_opacity,
                    css: new.css,
                    ..old
                }
            }
            "accueil" => {
                *self = Config {
                    widgets: new.widgets,
                    wallpaper: new.wallpaper,
                    wall_every: new.wall_every,
                    wall_from: new.wall_from,
                    wall_random: new.wall_random,
                    wall_moments: new.wall_moments,
                    wall_color: new.wall_color,
                    wall_motion: new.wall_motion,
                    wallpaper_dim: new.wallpaper_dim,
                    wall_blur: new.wall_blur,
                    wall_light: new.wall_light,
                    ..old
                }
            }
            "raccourcis" => self.keys.clear(),
            "vie-privee" => {
                *self = Config {
                    block_trackers: new.block_trackers,
                    block_cookies: new.block_cookies,
                    https_only: new.https_only,
                    do_not_track: new.do_not_track,
                    sites: new.sites,
                    ..old
                }
            }
            "tout" => {
                *self = Config {
                    custom_themes: old.custom_themes,
                    walls: old.walls,
                    layouts: old.layouts,
                    sound_files: old.sound_files,
                    mixes: old.mixes,
                    shortcuts: old.shortcuts,
                    homes: old.homes,
                    home_id: old.home_id,
                    extensions: old.extensions,
                    welcomed: true,
                    ..new
                }
            }
            _ => {}
        }
    }

    /// Le fond affiché, s'il existe encore.
    pub fn current_wall(&self) -> Option<&Wall> {
        self.walls.iter().find(|w| w.id == self.wall).filter(|_| self.wallpaper)
    }

    /// Change de fond et retient l'ancien.
    pub fn put_wall(&mut self, id: &str) {
        let old = std::mem::replace(&mut self.wall, id.into());
        if old != id && !old.is_empty() {
            self.wall_past.retain(|w| *w != old);
            self.wall_past.push(old);
            let extra = self.wall_past.len().saturating_sub(30);
            self.wall_past.drain(..extra);
        }
    }

    /// Fond affiché avant celui-ci, s'il existe encore.
    pub fn last_wall(&mut self) -> Option<String> {
        while let Some(id) = self.wall_past.pop() {
            if id != self.wall && self.walls.iter().any(|w| w.id == id) {
                return Some(id);
            }
        }
        None
    }

    /// Fond suivant dans la sélection choisie ; rien s'il n'y a pas de quoi changer.
    pub fn next_wall(&self) -> Option<String> {
        self.wall_among(&self.wall_from)
    }

    /// Fond de la collection prévue à cette heure, sauf si celui affiché en fait déjà partie.
    pub fn moment_wall(&self, hour: u32) -> Option<String> {
        let moment = match hour {
            6..12 => 0,
            12..18 => 1,
            18..22 => 2,
            _ => 3,
        };
        let album = &self.wall_moments[moment];
        let there = self.current_wall().is_some_and(|w| w.album == *album || album == "favoris" && w.favorite);
        if album.is_empty() || there { None } else { self.wall_among(album) }
    }

    fn wall_among(&self, from: &str) -> Option<String> {
        let mut pool: Vec<&str> = self
            .walls
            .iter()
            .filter(|w| match from {
                "tous" => true,
                "favoris" => w.favorite,
                album => w.album == album,
            })
            .map(|w| w.id.as_str())
            .collect();
        if self.wall_random && pool.len() > 1 {
            pool.retain(|id| *id != self.wall);
            // La moitié la moins récemment vue : le hasard seul montrerait souvent deux fois le même.
            pool.sort_by_key(|id| self.wall_past.iter().rposition(|p| p == id).map_or(0, |n| n + 1));
            pool.truncate(pool.len().div_ceil(2));
            let luck = getrandom::u32().unwrap_or(0) as usize;
            return Some(pool[luck % pool.len()].to_owned());
        }
        let at = pool.iter().position(|id| *id == self.wall).map_or(0, |i| i + 1);
        pool.get(at % pool.len().max(1)).filter(|id| **id != self.wall).map(ToString::to_string)
    }

    /// Thème modifiable : retoucher un thème intégré en crée une copie personnelle.
    pub fn editable_theme(&mut self) -> &mut Theme {
        if !self.custom_themes.iter().any(|t| t.id == self.theme) {
            let mut copy = self.current_theme().clone();
            copy.name = format!("{} (perso)", copy.name);
            self.add_theme(copy);
        }
        let id = self.theme.clone();
        self.custom_themes.iter_mut().find(|t| t.id == id).expect("thème ajouté ci-dessus")
    }

    pub fn add_theme(&mut self, mut theme: Theme) {
        let used = |id: &str| self.custom_themes.iter().any(|t| t.id == id);
        theme.id = (1..).map(|n| format!("perso-{n}")).find(|id| !used(id)).expect("suite infinie");
        self.theme.clone_from(&theme.id);
        self.custom_themes.push(theme);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Visit {
    pub title: String,
    pub count: u32,
    pub last: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub url: String,
    pub title: String,
    /// Vide : favori de la barre.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub group: u32,
    pub space: u32,
    /// Dernière fois à l'écran.
    pub seen: u64,
}

/// Groupe d'onglets.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub color: String,
    pub folded: bool,
}

/// Espace de travail : un jeu d'onglets affiché à la fois. L'espace 0 existe toujours.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Space {
    pub id: u32,
    pub name: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
    pub groups: Vec<Group>,
    pub spaces: Vec<Space>,
    pub space: u32,
    /// Onglets fermés, du plus ancien au plus récent. Un onglet privé n'y entre jamais.
    pub closed: Vec<Closed>,
    /// Sessions enregistrées par l'utilisateur.
    pub kept: Vec<Kept>,
}

/// Onglets d'un espace, mis de côté sous un nom.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub id: u32,
    pub name: String,
    pub when: u64,
    pub tabs: Vec<SavedTab>,
    pub groups: Vec<Group>,
}

/// Onglet fermé, avec de quoi le remettre à sa place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Closed {
    pub url: String,
    pub title: String,
    pub when: u64,
    pub group: u32,
    pub space: u32,
}

pub struct Store {
    dir: PathBuf,
    writer: Writer,
    pub config: Config,
    pub history: HashMap<String, Visit>,
    pub bookmarks: Vec<Link>,
    pub session: Session,
    pub focus: Focus,
    pub downloads: Vec<Fetched>,
    /// Minutes par site, jour par jour (jours depuis 1970) ; tenu seulement si le widget « Temps passé » existe.
    pub time: BTreeMap<u32, BTreeMap<String, u32>>,
    /// Traqueurs arrêtés, jour par jour. Rien n'y dit sur quel site.
    pub shield: BTreeMap<u32, Counts>,
}

/// Téléchargement terminé ou échoué, gardé d'une fois sur l'autre.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fetched {
    pub url: String,
    pub path: PathBuf,
    pub size: i64,
    pub when: u64,
    pub failed: bool,
    /// Ce qui a interrompu le téléchargement.
    pub error: String,
}

impl Store {
    pub fn load(dir: &Path) -> Self {
        let mut config: Config = read(&dir.join("reglages.json"));
        config.custom_themes.retain(Theme::is_valid);
        let old = config.look < LOOK;
        config.migrate(dir);
        if old {
            // Tout de suite : le fond vient d'être déplacé, une fermeture brutale en perdrait la trace.
            _ = serde_json::to_vec(&config).map(|data| write_bytes(&dir.join("reglages.json"), &data));
        }
        // Une sauvegarde restaurée peut venir de n'importe où.
        let number = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
        config.walls.retain(|w| number(&w.id));
        config.sound_files.retain(|s| number(&s.id));
        keys::clean(&mut config.keys);
        modules::clean_toolbar(&mut config.toolbar);
        widgets::clean(&mut config.widgets);
        homes::clean(&mut config);
        config.layouts.iter_mut().for_each(|l| widgets::clean(&mut l.widgets));
        Self {
            dir: dir.into(),
            writer: Writer::default(),
            config,
            history: read(&dir.join("historique.json")),
            bookmarks: read(&dir.join("favoris.json")),
            session: read(&dir.join("session.json")),
            focus: read(&dir.join("productivite.json")),
            downloads: read(&dir.join("telechargements.json")),
            time: read(&dir.join("temps.json")),
            shield: read(&dir.join("protections.json")),
        }
    }

    /// Confie au fil d'écriture les fichiers qui ont changé.
    pub fn save(&mut self) -> io::Result<()> {
        let files = [
            ("reglages.json", serde_json::to_vec(&self.config)?),
            ("historique.json", serde_json::to_vec(&self.history)?),
            ("favoris.json", serde_json::to_vec(&self.bookmarks)?),
            ("productivite.json", serde_json::to_vec(&self.focus)?),
            ("telechargements.json", serde_json::to_vec(&self.downloads)?),
            ("session.json", serde_json::to_vec(&self.session)?),
            ("temps.json", serde_json::to_vec(&self.time)?),
            ("protections.json", serde_json::to_vec(&self.shield)?),
        ];
        for (name, data) in files {
            self.writer.send(&self.dir, name, data);
        }
        Ok(())
    }

    /// Attend que tout soit sur le disque : avant de quitter, de sauvegarder ou de restaurer.
    pub fn flush(&self) -> Result<(), String> {
        self.writer.flush()
    }

    /// Une minute de plus sur ce site ; sept jours sont gardés.
    pub fn spend(&mut self, day: u32, site: &str) {
        *self.time.entry(day).or_default().entry(site.into()).or_default() += 1;
        self.time.retain(|d, _| *d + 7 > day);
    }

    /// Ajoute des blocages au journal ; trente jours sont gardés.
    pub fn stopped(&mut self, day: u32, counts: &Counts) {
        let today = self.shield.entry(day).or_default();
        for (domain, count) in counts {
            *today.entry(domain.clone()).or_default() += count;
        }
        self.shield.retain(|d, _| *d + 30 > day);
    }

    pub fn visit(&mut self, url: &str) {
        let entry = self.history.entry(url.into()).or_insert(Visit { title: String::new(), count: 0, last: 0 });
        entry.count += 1;
        entry.last = now();
        self.trim_history();
    }

    pub fn trim_history(&mut self) {
        if self.history.len() > MAX_HISTORY {
            // Purge par lot de 10 % pour ne pas trier à chaque visite.
            let mut ages: Vec<u64> = self.history.values().map(|v| v.last).collect();
            ages.sort_unstable();
            let limit = ages[ages.len() - MAX_HISTORY * 9 / 10];
            self.history.retain(|_, v| v.last > limit);
        }
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str) {
        if self.is_bookmarked(url) {
            self.bookmarks.retain(|b| b.url != url);
        } else {
            self.bookmarks.push(Link { url: url.into(), title: title.into(), ..Link::default() });
        }
    }
}

enum Job {
    Write(PathBuf, &'static str, Vec<u8>),
    Flush(mpsc::Sender<()>),
}

/// Fil d'écriture : l'interface n'attend jamais le disque, et les écritures gardent leur ordre.
#[derive(Default)]
struct Writer {
    jobs: Option<mpsc::Sender<Job>>,
    /// Empreinte de ce qui a été confié : un fichier inchangé n'est pas réécrit.
    sent: HashMap<&'static str, u64>,
    /// Écritures ratées, à reprendre à l'enregistrement suivant.
    failed: Arc<Mutex<Vec<(&'static str, String)>>>,
}

impl Writer {
    fn send(&mut self, dir: &Path, name: &'static str, data: Vec<u8>) {
        let mut hasher = DefaultHasher::new();
        data.hash(&mut hasher);
        let print = hasher.finish();
        let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        let retry = failed.iter().any(|(n, _)| *n == name);
        if self.sent.get(name) == Some(&print) && !retry {
            return;
        }
        failed.retain(|(n, _)| *n != name);
        drop(failed);
        self.sent.insert(name, print);
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel();
            let failed = Arc::clone(&self.failed);
            thread::spawn(move || {
                for job in queue {
                    match job {
                        Job::Flush(done) => _ = done.send(()),
                        Job::Write(path, name, data) => {
                            let folder = path.parent().map_or(Ok(()), fs::create_dir_all);
                            if let Err(error) = folder.and_then(|()| write_bytes(&path, &data)) {
                                eprintln!("{} non enregistré : {error}", path.display());
                                let mut failed = failed.lock().unwrap_or_else(PoisonError::into_inner);
                                failed.push((name, error.to_string()));
                            }
                        }
                    }
                }
            });
            jobs
        });
        _ = jobs.send(Job::Write(dir.join(name), name, data));
    }

    fn flush(&self) -> Result<(), String> {
        if let Some(jobs) = &self.jobs {
            let (done, wait) = mpsc::channel();
            _ = jobs.send(Job::Flush(done));
            _ = wait.recv();
        }
        let failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        failed.first().map_or(Ok(()), |(name, error)| Err(format!("{name} : {error}")))
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        _ = self.flush();
    }
}

/// Fichier absent : valeurs par défaut. Fichier illisible : mis de côté, jamais écrasé.
fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let parsed = match fs::read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return T::default(),
        Err(error) => Err(error.to_string()),
        Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
    };
    parsed.unwrap_or_else(|error| {
        eprintln!("{} illisible ({error}), copie conservée en .corrompu", path.display());
        // Une copie déjà gardée peut être la bonne : elle n'est pas écrasée.
        let aside = path.with_extension("corrompu");
        let aside = if aside.exists() { path.with_extension(format!("corrompu-{}", now())) } else { aside };
        _ = fs::rename(path, aside);
        T::default()
    })
}

/// Remplace le fichier d'un coup : une coupure laisse l'ancien intact.
pub fn write_bytes(path: &Path, data: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    let mut file = fs::File::create(&temp)?;
    file.write_all(data)?;
    // Sans cela, une panne de courant peut laisser le nouveau nom sur un contenu vide.
    file.sync_all()?;
    drop(file);
    fs::rename(temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ferrox-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn store_survives_reload_and_corruption() {
        let dir = temp("store");
        let mut store = Store::load(&dir);
        store.config.radius = 3;
        store.visit("https://a.fr/");
        store.toggle_bookmark("https://a.fr/", "A");
        store.save().unwrap();
        store.flush().unwrap();
        fs::write(dir.join("favoris.json"), "{oups").unwrap();
        let store = Store::load(&dir);
        assert_eq!((store.config.radius, store.history["https://a.fr/"].count), (3, 1));
        assert!(store.bookmarks.is_empty() && dir.join("favoris.corrompu").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unreadable_files_are_set_aside_never_replaced() {
        let dir = temp("illisible");
        fs::write(dir.join("favoris.corrompu"), "ancienne copie").unwrap();
        fs::write(dir.join("favoris.json"), b"[{\"url\":\"https://a.fr/\",\"title\":\"\xe9\"}]").unwrap();
        Store::load(&dir);
        let kept =
            fs::read_dir(&dir).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().contains("corrompu"));
        assert_eq!(kept.count(), 2);
        assert_eq!(fs::read_to_string(dir.join("favoris.corrompu")).unwrap(), "ancienne copie");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_changed_files_are_written_and_failures_are_retried() {
        let dir = temp("ecriture");
        let mut store = Store::load(&dir);
        store.save().unwrap();
        store.flush().unwrap();
        // Retiré pour voir s'il revient : seul un fichier modifié doit être réécrit.
        fs::remove_file(dir.join("favoris.json")).unwrap();
        store.config.radius = 4;
        store.save().unwrap();
        store.flush().unwrap();
        assert!(!dir.join("favoris.json").exists());
        assert!(fs::read_to_string(dir.join("reglages.json")).unwrap().contains("\"radius\":4"));

        // Un dossier à la place du fichier temporaire : l'écriture échoue, puis réussit une fois l'obstacle levé.
        fs::create_dir(dir.join("favoris.tmp")).unwrap();
        store.toggle_bookmark("https://a.fr/", "A");
        store.save().unwrap();
        assert!(store.flush().unwrap_err().contains("favoris.json"));
        fs::remove_dir(dir.join("favoris.tmp")).unwrap();
        store.save().unwrap();
        store.flush().unwrap();
        assert_eq!(Store::load(&dir).bookmarks.len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn editing_builtin_theme_forks_it_once() {
        let mut config = Config::default();
        config.editable_theme().accent = "#123456".into();
        config.editable_theme().bar = "#ffffff".into();
        assert_eq!((config.custom_themes.len(), config.theme.as_str()), (1, "perso-1"));
        assert!(!config.current_theme().is_dark());
        assert_eq!(Theme::builtin()[0].accent, "#d66c46");
    }

    #[test]
    fn untouched_look_follows_the_new_one() {
        let dir = std::env::temp_dir().join(format!("ferrox-look-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let load = |json: &str| {
            fs::write(dir.join("reglages.json"), json).unwrap();
            let config = Store::load(&dir).config;
            (config.radius, config.font, config.look)
        };
        assert_eq!(load(r#"{"module":"ferrox","radius":8,"font":"","look":0}"#), (12, "Poppins".into(), 2));
        assert_eq!(load(r#"{"module":"ferrox","radius":3,"font":"","look":0}"#), (3, String::new(), 2));
        assert_eq!(load(r#"{"module":"ferrox","radius":8,"font":"","look":1}"#), (8, String::new(), 2));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_of_0_4_are_kept() {
        let dir = temp("migration");
        fs::write(dir.join("fond"), "GIF89a").unwrap();
        fs::write(
            dir.join("reglages.json"),
            r#"{"look":1,"wallpaper":true,"wallpaper_video":true,"wallpaper_version":4,"clock":false,"search":true,
            "tiles":true,"home_button":true,"engine":"perso","custom_engine":"https://moi.fr/?q=%s"}"#,
        )
        .unwrap();
        let mut store = Store::load(&dir);
        let config = &store.config;
        assert!(config.welcomed && config.toolbar.contains(&"accueil".into()));
        assert_eq!(config.current_wall().map(|w| (w.id.as_str(), w.video)), Some(("1", true)));
        assert!(dir.join("fonds/1").exists() && !dir.join("fond").exists());
        assert!(
            config.widgets.iter().all(|w| w.kind != "horloge") && config.widgets.iter().any(|w| w.kind == "recherche")
        );
        assert_eq!(crate::nav::search(config, "x"), "https://moi.fr/?q=x");
        store.save().unwrap();
        store = Store::load(&dir);
        assert_eq!((store.config.walls.len(), store.config.engines.iter().filter(|e| e.id == "perso").count()), (1, 1));
        assert!(!Store::load(&temp("neuf")).config.welcomed);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn walls_rotate_inside_the_chosen_set() {
        let wall =
            |id: &str, favorite, album: &str| Wall { id: id.into(), favorite, album: album.into(), ..Wall::default() };
        let walls = vec![wall("1", true, ""), wall("2", false, "mer"), wall("3", true, "mer")];
        let mut config = Config { walls, wall: "1".into(), ..Config::default() };
        assert_eq!(config.next_wall().as_deref(), Some("2"));
        config.wall_from = "favoris".into();
        assert_eq!(config.next_wall().as_deref(), Some("3"));
        config.wall = "3".into();
        assert_eq!(config.next_wall().as_deref(), Some("1"));
        config.wall_from = "inconnue".into();
        assert_eq!(config.next_wall(), None);

        // Au hasard : jamais celui affiché, ni le dernier vu quand il y a le choix.
        (config.wall_from, config.wall_random, config.wallpaper) = ("tous".into(), true, true);
        for _ in 0..20 {
            let (now, before) = (config.wall.clone(), config.wall_past.last().cloned());
            let next = config.next_wall().unwrap();
            assert!(next != now && Some(&next) != before.as_ref());
            config.put_wall(&next);
        }
        config.put_wall("1");
        config.put_wall("2");
        assert_eq!(config.last_wall().as_deref(), Some("1"));

        config.wall_moments[3] = "mer".into();
        assert_eq!((config.moment_wall(8), config.moment_wall(23)), (None, None)); // le 2 est déjà dans « mer »
        config.wall = "1".into();
        assert!(config.moment_wall(3).is_some_and(|w| w != "1"));
    }

    #[test]
    fn builtin_themes_are_readable() {
        for theme in Theme::builtin() {
            assert!(theme.is_valid(), "{}", theme.id);
            for back in [&theme.bar, &theme.field, &theme.frame] {
                let (a, b) = (luminance(&theme.text), luminance(back));
                let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(contrast >= 7.0, "{} : {contrast:.1}", theme.id);
            }
        }
        let evil = Theme { accent: "red;}*{display:none".into(), ..Theme::builtin()[0].clone() };
        assert!(!evil.is_valid());
    }

    #[test]
    fn history_is_bounded() {
        let mut store = Store::load(Path::new("/inexistant"));
        for n in 0..=MAX_HISTORY {
            store.history.insert(n.to_string(), Visit { title: String::new(), count: 1, last: n as u64 });
        }
        store.visit("https://a.fr/");
        assert!(store.history.len() < MAX_HISTORY && store.history.contains_key("https://a.fr/"));
    }

    #[test]
    fn downloads_never_overwrite_or_escape() {
        let dir = temp("dl");
        fs::write(dir.join("a.zip"), "").unwrap();
        assert_eq!(unique_path(&dir, "a.zip"), dir.join("a (1).zip"));
        assert_eq!(unique_path(&dir, "../../b"), dir.join("b"));
        fs::remove_dir_all(dir).unwrap();
    }
}
