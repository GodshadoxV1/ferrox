//! Données persistantes : réglages, thèmes, historique, favoris, session.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_HISTORY: usize = 20_000;

/// Dossier de données (`FERROX_DATA` permet un profil séparé, utilisé par les tests).
pub fn data_dir() -> &'static Path {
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
    pub engine: String,
    pub custom_engine: String,
    /// Envoyer la frappe à Google pour compléter la recherche.
    pub web_suggest: bool,
    pub home: String,
    pub side_tabs: bool,
    pub bookmarks_bar: bool,
    pub home_button: bool,
    pub tab_style: String,
    pub font: String,
    pub font_size: u32,
    pub radius: u32,
    pub density: u32,
    pub css: String,
    pub wallpaper: bool,
    /// Le fond est une vidéo, pas une image.
    pub wallpaper_video: bool,
    pub wallpaper_dim: u32,
    pub wallpaper_version: u64,
    pub clock: bool,
    pub search: bool,
    pub tiles: bool,
    /// Raccourcis de la page Nouvel onglet, ajoutés à la main.
    pub shortcuts: Vec<Link>,
    /// Version de l'apparence de base ; absente (0) avant la 0.3.
    #[serde(default)]
    pub look: u32,
    pub restore: bool,
    pub sleep_minutes: u32,
    pub ask_download: bool,
    pub native_frame: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            module: "ferrox".into(),
            theme: "ferrox".into(),
            custom_themes: Vec::new(),
            engine: "google".into(),
            custom_engine: String::new(),
            web_suggest: true,
            home: String::new(),
            side_tabs: false,
            bookmarks_bar: true,
            home_button: false,
            tab_style: "plein".into(),
            font: "Poppins".into(),
            font_size: 13,
            radius: 12,
            density: 1,
            css: String::new(),
            wallpaper: false,
            wallpaper_video: false,
            wallpaper_dim: 35,
            wallpaper_version: 0,
            clock: true,
            search: true,
            tiles: true,
            shortcuts: Vec::new(),
            look: 1,
            restore: true,
            sleep_minutes: 30,
            ask_download: false,
            native_frame: false,
        }
    }
}

impl Config {
    pub fn current_theme(&self) -> &Theme {
        let builtin = Theme::builtin();
        builtin.iter().chain(&self.custom_themes).find(|t| t.id == self.theme).unwrap_or(&builtin[0])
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

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<Link>,
    pub active: usize,
}

pub struct Store {
    dir: PathBuf,
    pub config: Config,
    pub history: HashMap<String, Visit>,
    pub bookmarks: Vec<Link>,
    pub session: Session,
}

impl Store {
    pub fn load(dir: &Path) -> Self {
        let mut config: Config = read(&dir.join("reglages.json"));
        config.custom_themes.retain(Theme::is_valid);
        if config.look == 0 {
            config.look = 1;
            // Apparence d'origine jamais retouchée : elle suit la nouvelle. Sinon, on garde les choix faits.
            if (config.module.as_str(), config.radius, config.font.as_str()) == ("ferrox", 8, "") {
                (config.radius, config.font) = (12, "Poppins".into());
            }
        }
        Self {
            dir: dir.into(),
            config,
            history: read(&dir.join("historique.json")),
            bookmarks: read(&dir.join("favoris.json")),
            session: read(&dir.join("session.json")),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        write(&self.dir.join("reglages.json"), &self.config)?;
        write(&self.dir.join("historique.json"), &self.history)?;
        write(&self.dir.join("favoris.json"), &self.bookmarks)?;
        write(&self.dir.join("session.json"), &self.session)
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

/// Fichier absent : valeurs par défaut. Fichier illisible : mis de côté, jamais écrasé.
fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = fs::read_to_string(path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|error| {
        eprintln!("{} illisible ({error}), copie conservée en .corrompu", path.display());
        let _ = fs::rename(path, path.with_extension("corrompu"));
        T::default()
    })
}

/// Écriture atomique : une coupure ne laisse jamais un fichier tronqué.
fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    fs::write(&temp, serde_json::to_vec(value)?)?;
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
        fs::write(dir.join("favoris.json"), "{oups").unwrap();
        let store = Store::load(&dir);
        assert_eq!((store.config.radius, store.history["https://a.fr/"].count), (3, 1));
        assert!(store.bookmarks.is_empty() && dir.join("favoris.corrompu").exists());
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
        assert_eq!(load(r#"{"module":"ferrox","radius":8,"font":""}"#), (12, "Poppins".into(), 1));
        assert_eq!(load(r#"{"module":"ferrox","radius":3,"font":""}"#), (3, String::new(), 1));
        assert_eq!(load(r#"{"module":"ferrox","radius":8,"font":"","look":1}"#), (8, String::new(), 1));
        fs::remove_dir_all(dir).unwrap();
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
