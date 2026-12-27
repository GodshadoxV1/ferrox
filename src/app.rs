//! État de l'application et boucle d'événements (fil d'interface de CEF).

mod files;
mod home;
mod tabs;

pub use files::Offer;
pub use home::closed_now;

use crate::{
    archive::{self, Restore},
    diag,
    downloads::Download,
    engine, ext,
    focus::Phase,
    handlers::{Dock, FULLSCREEN, MENU, MainWindow, NEXT_ID, QUITTING, TabClient, TabView, is_page},
    homes,
    import::{self, Found, Preview},
    keys::NUMBERS,
    meteo::Weather,
    modules,
    nav::{self, Suggestion},
    net, prism, profiles,
    scheme::{CONFIG, Factory, Msg, SCHEME, text},
    settings::{self, Facts},
    shield,
    store::{Closed, Engine, Group, Kept, Link, SavedTab, Space, Store, Theme, base_dir, data_dir, now, rgb},
    vault::Vault,
    view::{self, Bar, Player, TabInfo},
    widgets::{Live, Widget},
};
use cef::{rc::*, *};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicI32, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

/// Onglets fermés gardés d'une fois sur l'autre.
const MAX_CLOSED: usize = 100;

/// Identifiants réservés aux trois vues de l'interface ; les onglets commencent à [`FIRST_TAB`].
pub const TOP: u32 = 1;
pub const SIDE: u32 = 2;
pub const POP: u32 = 3;
pub const FIRST_TAB: u32 = 10;
pub const SIDE_W: i32 = 236;
/// Hauteur courante de la barre du haut, lue par la mise en page de CEF.
pub static TOP_H: AtomicI32 = AtomicI32::new(120);
pub static PANEL_W: AtomicI32 = AtomicI32::new(400);

const NEWTAB: &str = "ferrox://newtab/";

pub enum Ev {
    Ready(Vec<String>),
    Window(Window),
    Created(u32, Browser),
    Closing(u32),
    Popup(u32, u32, bool, BrowserView),
    Ui(i32, Msg),
    Act(&'static str),
    Open(u32, String, bool),
    Search(u32, String),
    Copy(String),
    Address(u32, String),
    Title(u32, String),
    Icon(u32, String),
    Loading(u32, bool, bool, bool),
    Failed(u32, String, String),
    Crashed(u32),
    Fullscreen(bool),
    Capture(u32, bool),
    Focused(u32),
    Found(i32, i32),
    Suggested(String, Vec<String>),
    Download(u32, Download, Option<DownloadItemCallback>),
    Offer(u32, Offer),
    /// Réponse de Prism pour un téléchargement proposé.
    Handed(u32, Option<prism::Answer>),
    Prism(Option<Vec<Download>>),
    PrismPoll,
    PrismSeen(bool),
    Go(u32, String),
    /// Adresse HTTP que Ferrox vient de passer en HTTPS.
    Upgraded(u32, String),
    Shut(u32, String),
    Key(String),
    Picked(&'static str, PathBuf),
    Reading(String),
    Examined(String, Result<Found, String>),
    /// Suite, sur le fil d'interface, d'un travail confié à [`background`].
    Done(Box<dyn FnOnce(&mut App) + Send>),
    City(String, Vec<u8>),
    Weather(String, Weather),
    /// Nouvelle mesure de la mémoire et du processeur.
    Pulse,
    /// Des traqueurs viennent d'être bloqués.
    Tally,
    Timer,
    Quiet,
    Prefs,
    Permission(u32, u64, String, String, PermissionPromptCallback),
    PermissionGone(u64),
    Media(u32, String, String, u32, MediaAccessCallback),
    Auth(u32, String, AuthCallback),
    DragRegions(Vec<DraggableRegion>),
    Relaunch(Vec<String>),
    Resized,
    ToastOver(u32),
    Save,
    Tick,
}

static QUEUE: Mutex<VecDeque<Ev>> = Mutex::new(VecDeque::new());

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}
/// Une tâche en retard ne doit pas recréer l'application : elle écraserait la session par du vide.
static DROPPED: AtomicBool = AtomicBool::new(false);

wrap_task! {
    struct Pump;
    impl Task {
        fn execute(&self) { pump(); }
    }
}

wrap_task! {
    struct Later { event: Arc<Mutex<Option<Ev>>> }
    impl Task {
        fn execute(&self) {
            if let Some(event) = self.event.lock().expect("tâche").take() {
                emit(event);
            }
        }
    }
}

wrap_request_context_handler! {
    struct Prefs;
    impl RequestContextHandler {
        fn on_request_context_initialized(&self, _context: Option<&mut RequestContext>) { emit(Ev::Prefs); }
    }
}

wrap_completion_callback! {
    struct Cleared;
    impl CompletionCallback {}
}

/// Émet un événement plus tard.
pub fn later(event: Ev, milliseconds: u64) {
    let event = Arc::new(Mutex::new(Some(event)));
    post_delayed_task(ThreadId::UI, Some(&mut Later::new(event)), milliseconds as i64);
}

/// Fait un travail long hors du fil d'interface, puis en rend le résultat à l'application.
fn background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(&mut App, T) + Send + 'static,
) {
    thread::spawn(move || {
        let result = work();
        emit(Ev::Done(Box::new(move |app| then(app, result))));
    });
}

/// Données lues avant Chromium, dont le démarrage dépend de certains réglages.
static START: Mutex<Option<Store>> = Mutex::new(None);
/// Extensions chargées pour cette session.
static LOADED: OnceLock<String> = OnceLock::new();
static RELAUNCH: AtomicBool = AtomicBool::new(false);

/// À appeler une fois, dans le processus principal seulement.
pub fn start() {
    let store = Store::load(data_dir());
    CONFIG.write().expect("réglages").clone_from(&store.config);
    crate::langue::set(&store.config.language);
    _ = LOADED.set(ext::enabled(&store.config.extensions));
    thread::spawn(|| {
        if let Err(error) = archive::copy_day(data_dir(), now(), false) {
            eprintln!("Copie du jour impossible : {error}");
        }
    });
    thread::spawn(|| shield::load_list(data_dir()));
    *START.lock().unwrap_or_else(PoisonError::into_inner) = Some(store);
}

pub fn extensions() -> &'static str {
    LOADED.get().map_or("", String::as_str)
}

pub fn languages() -> String {
    let config = CONFIG.read().expect("réglages");
    let list = config.languages.split(',').map(str::trim);
    let list: Vec<&str> =
        list.filter(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).collect();
    if list.is_empty() { "fr-FR,fr,en-US,en".into() } else { list.join(",") }
}

/// À appeler une fois Chromium arrêté : son dossier n'accepte qu'un processus.
pub fn relaunch_if_asked() {
    let Ok(exe) = std::env::current_exe() else { return };
    if RELAUNCH.load(Relaxed)
        && let Err(error) = Command::new(exe).spawn()
    {
        eprintln!("Redémarrage impossible : {error}");
    }
}

/// Appelable depuis n'importe quel fil.
pub fn emit(event: Ev) {
    QUEUE.lock().expect("file").push_back(event);
    post_task(ThreadId::UI, Some(&mut Pump::new()));
}

pub fn pump() {
    APP.with(|cell| {
        // Déjà en cours (boucle imbriquée d'une boîte de dialogue) : l'appel externe finira la file.
        let Ok(mut slot) = cell.try_borrow_mut() else { return };
        if DROPPED.load(Relaxed) {
            return;
        }
        let mut changed = false;
        loop {
            let Some(event) = QUEUE.lock().expect("file").pop_front() else { break };
            slot.get_or_insert_with(App::new).handle(event);
            changed = true;
        }
        if let Some(app) = slot.as_mut().filter(|_| changed) {
            app.refresh();
        }
    });
}

/// Libère toutes les références CEF ; à appeler avant `shutdown`.
pub fn drop_app() {
    DROPPED.store(true, Relaxed);
    let app = APP.with(|cell| cell.borrow_mut().take());
    QUEUE.lock().expect("file").clear();
    drop(app);
}

/// Une des trois vues de l'interface.
#[derive(Default)]
struct Ui {
    view: Option<BrowserView>,
    browser: Option<Browser>,
    ready: bool,
    sent: HashMap<&'static str, String>,
}

impl Ui {
    /// N'envoie que les régions qui ont changé.
    fn push(&mut self, regions: Vec<(&'static str, String)>) {
        if !self.ready {
            return;
        }
        let new: HashMap<_, _> = regions.into_iter().filter(|(id, html)| self.sent.get(id) != Some(html)).collect();
        if !new.is_empty() {
            run(self.browser.as_ref(), &format!("F.patch({})", json(&new)));
            self.sent.extend(new);
        }
    }

    fn focus(&self, id: &str) {
        if let Some(view) = &self.view {
            view.request_focus();
        }
        run(self.browser.as_ref(), &format!("F.focus({})", json(&id)));
    }
}

fn run(browser: Option<&Browser>, script: &str) {
    if let Some(frame) = browser.and_then(ImplBrowser::main_frame) {
        frame.execute_java_script(Some(&script.into()), None, 0);
    }
}

/// N'agit que sur nos pages : pendant un changement de page, le cadre peut encore être celui du site
/// précédent, qui recevrait sinon l'historique ou les favoris. Les barres, elles, ne quittent jamais
/// ferrox:// ; y filtrer perdrait les envois faits avant que le moteur n'annonce leur adresse.
fn run_in_tab(tab: &Tab, script: &str) {
    let ours = |frame: &Frame| text(&frame.url()).starts_with("ferrox://");
    if tab.browser.as_ref().and_then(ImplBrowser::main_frame).is_some_and(|frame| ours(&frame)) {
        run(tab.browser.as_ref(), script);
    }
}

fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("données sérialisables")
}

struct Tab {
    info: TabInfo,
    view: Option<BrowserView>,
    browser: Option<Browser>,
    used: Instant,
    /// Dans le panneau de droite, pas parmi les onglets.
    docked: bool,
    /// Adresse épinglée qui a ouvert ce panneau : la page, elle, peut naviguer.
    origin: String,
    /// Dernière fois à l'écran, gardée d'une fois sur l'autre.
    seen: u64,
    capture: bool,
    error: Option<(String, String)>,
    /// La page d'erreur a remplacé la page en échec.
    error_shown: bool,
    probe: Option<Registration>,
    /// Adresse fermée par une séance de travail.
    shut: Option<String>,
    /// Adresse d'origine d'une page passée en HTTPS, pour pouvoir y revenir si le site n'en a pas.
    plain: Option<String>,
}

impl Tab {
    fn new(id: u32, url: &str) -> Self {
        Self {
            info: TabInfo { id, url: url.into(), asleep: true, ..Default::default() },
            view: None,
            browser: None,
            used: Instant::now(),
            docked: false,
            origin: String::new(),
            seen: now(),
            capture: false,
            error: None,
            error_shown: false,
            probe: None,
            shut: None,
            plain: None,
        }
    }

    /// Commande DevTools. `done` ne vient jamais si la page est figée ou se ferme, ni si une autre part avant sa
    /// réponse : la dernière demande l'emporte.
    fn ask(
        &mut self,
        method: &str,
        params: serde_json::Value,
        done: impl FnOnce(&mut App, serde_json::Value) + Send + 'static,
    ) {
        let Some(host) = self.browser.as_ref().and_then(ImplBrowser::host) else { return };
        let call = Arc::new(AtomicI32::new(-1));
        let answer: Answered = Box::new(done);
        self.probe = host
            .add_dev_tools_message_observer(Some(&mut Probe::new(call.clone(), Arc::new(Mutex::new(Some(answer))))));
        let text = CefString::from(params.to_string().as_str());
        let mut params = parse_json(Some(&text), JsonParserOptions::default()).and_then(|v| v.dictionary());
        call.store(host.execute_dev_tools_method(0, Some(&method.into()), params.as_mut()), Relaxed);
    }

    /// Évalue un script dans la page. Ce qu'il rend vient du site : à traiter comme tel.
    fn evaluate(&mut self, script: &str, done: impl FnOnce(&mut App, serde_json::Value) + Send + 'static) {
        let params = serde_json::json!({ "expression": script, "returnByValue": true, "awaitPromise": true, "userGesture": true });
        self.ask("Runtime.evaluate", params, |app, mut value| done(app, value["result"]["value"].take()));
    }

    /// Fait partie de la session enregistrée.
    fn kept(&self) -> bool {
        !self.info.private && !self.info.brief && !self.info.url.is_empty()
    }

    fn page(&self) -> Option<&str> {
        self.info.url.strip_prefix("ferrox://").map(|rest| rest.trim_end_matches('/'))
    }
}

/// Bandeau sous la barre d'adresse.
enum Band {
    Find(String),
    Permission(u32, u64, String, String, PermissionPromptCallback),
    Media(u32, String, String, u32, MediaAccessCallback),
    Auth(u32, String, String, String, AuthCallback),
    /// Fin d'un minuteur : widget, phase finie, phase proposée.
    Phase(u32, Phase, Option<Phase>),
    /// Moteur trop vieux pour être sûr.
    Engine(String),
}

/// Menu affiché.
#[derive(PartialEq)]
enum Shown {
    Main,
    Spaces,
    Tab(u32),
    Group(u32),
    Profiles,
    Panels,
    Extensions,
    Media,
    /// Site affiché : protections et règles.
    Site,
    /// Comptes à choisir pour remplir un formulaire.
    Logins(String),
}

#[derive(PartialEq)]
enum Popup {
    Closed,
    Suggestions,
    Menu,
    /// Message qui passe : il cède la place à tout le reste.
    Toast,
}

#[derive(Default)]
struct Omni {
    items: Vec<Suggestion>,
    selected: Option<usize>,
    typed: String,
    /// Onglet dont le champ de recherche reçoit la liste ; sinon, la barre d'adresse.
    page: Option<u32>,
    /// Coin et largeur de la liste sous la barre d'adresse.
    place: (i32, i32, i32),
    /// Chromium abandonne une requête dont la référence disparaît.
    _request: Option<Urlrequest>,
}

pub(crate) struct App {
    store: Store,
    tabs: Vec<Tab>,
    /// Pages ouvertes dans le panneau de droite. À part des onglets : rien de ce qui les trie, les endort ou les
    /// enregistre ne doit y toucher.
    docked: Vec<Tab>,
    dock: Option<Panel>,
    /// Page montrée dans le panneau ; 0 : panneau replié.
    panel: u32,
    active: u32,
    window: Option<Window>,
    middle: Option<Panel>,
    content: Option<Panel>,
    top: Ui,
    side: Ui,
    pop: Ui,
    overlay: Option<OverlayController>,
    popup: Popup,
    omni: Omni,
    /// Filtre et nombre de lignes de la page Historique.
    history: (String, usize),
    bands: VecDeque<Band>,
    found: String,
    downloads: Vec<(Download, Option<DownloadItemCallback>)>,
    private: Option<RequestContext>,
    urls: Vec<String>,
    saving: bool,
    leaving: bool,
    fullscreen: bool,
    groups: Vec<Group>,
    spaces: Vec<Space>,
    /// Espace de travail affiché ; 0 est le principal.
    space: u32,
    shown: Shown,
    menu_at: (i32, i32),
    /// Le système est en mode sombre.
    dark: bool,
    live: Live,
    /// Dernière demande de météo par ville.
    asked: HashMap<String, u64>,
    /// Requêtes en cours : les lâcher les annulerait.
    requests: Vec<Urlrequest>,
    /// Dispositions précédentes de la page Nouvel onglet.
    undo: Vec<Vec<Widget>>,
    wall_turned: u64,
    /// Fin de la pause accordée à une séance de travail.
    focus_pause: u64,
    offers: Vec<Offer>,
    /// Annulation chez Chromium des téléchargements dont la destination n'est pas encore fixée.
    held: HashMap<u32, DownloadItemCallback>,
    handed: HashSet<u32>,
    /// Phrase sur Prism, en tête des téléchargements.
    notice: String,
    prism_there: bool,
    /// Un téléchargement s'est terminé depuis la dernière visite de la page.
    fresh: bool,
    preview: Option<Preview>,
    /// Joindre à la sauvegarde l'historique, et les fonds, sons et extensions.
    backup: (bool, bool),
    restore: Option<Restore>,
    /// Les données viennent d'être remplacées sur le disque : ne plus rien y écrire.
    frozen: bool,
    /// Profils d'autres navigateurs, cherchés hors du fil d'interface.
    sources: Vec<import::Source>,
    /// Rubrique ou recherche à montrer dès que les réglages sont prêts.
    goal: Option<String>,
    /// Décalage de l'heure locale, en minutes, et dernière heure vue.
    clock: (Option<i64>, Option<u32>),
    /// Processus de Chromium à la dernière mesure, et taille de son cache.
    processes: Vec<diag::Process>,
    /// Traqueurs bloqués sur la page de chaque onglet.
    blocked: HashMap<u32, shield::Counts>,
    /// Origines autorisées pour cette fois : onglet, site.
    once: Vec<(u32, String)>,
    list_query: Option<Urlrequest>,
    list_said: String,
    /// Lecteurs trouvés dans les onglets.
    players: Vec<Player>,
    profile_said: String,
    cache: Option<u64>,
    pulsing: bool,
    /// Présent seulement pendant qu'une page montre les mesures.
    manager: Option<TaskManager>,
    /// Site dont on choisit le dossier.
    rule_site: String,
    toast: String,
    toasts: u32,
    /// Genre de fichiers et recherche de la page des téléchargements.
    dl_view: (String, String),
    /// Réponse à « Chromium est-il à jour ? », et la requête, qui s'arrête si on la lâche.
    engine_said: String,
    engine_query: Option<Urlrequest>,
    vault: Option<Result<Vault, String>>,
    has_vault: bool,
    /// Compte dont le mot de passe est affiché.
    reveal: u32,
    capture: String,
    editing: String,
    /// Ouvrir l'éditeur dès que la page Nouvel onglet est prête.
    edit: bool,
}

impl App {
    fn new() -> Self {
        let store = START.lock().unwrap_or_else(PoisonError::into_inner).take();
        let store = store.unwrap_or_else(|| Store::load(data_dir()));
        Self {
            store,
            tabs: Vec::new(),
            docked: Vec::new(),
            dock: None,
            panel: 0,
            active: 0,
            window: None,
            middle: None,
            content: None,
            top: Ui::default(),
            side: Ui::default(),
            pop: Ui::default(),
            overlay: None,
            popup: Popup::Closed,
            omni: Omni::default(),
            history: (String::new(), view::HISTORY_STEP),
            bands: VecDeque::new(),
            found: String::new(),
            downloads: Vec::new(),
            private: None,
            urls: Vec::new(),
            saving: false,
            leaving: false,
            fullscreen: false,
            groups: Vec::new(),
            spaces: Vec::new(),
            space: 0,
            shown: Shown::Main,
            menu_at: (0, 0),
            dark: false,
            live: Live::default(),
            asked: HashMap::new(),
            requests: Vec::new(),
            undo: Vec::new(),
            wall_turned: now(),
            focus_pause: 0,
            offers: Vec::new(),
            held: HashMap::new(),
            handed: HashSet::new(),
            notice: String::new(),
            prism_there: false,
            fresh: false,
            preview: None,
            backup: (true, true),
            restore: None,
            frozen: false,
            sources: Vec::new(),
            goal: None,
            clock: (None, None),
            processes: Vec::new(),
            blocked: HashMap::new(),
            once: Vec::new(),
            list_query: None,
            list_said: String::new(),
            players: Vec::new(),
            profile_said: String::new(),
            cache: None,
            pulsing: false,
            manager: None,
            rule_site: String::new(),
            toast: String::new(),
            toasts: 0,
            dl_view: Default::default(),
            engine_said: String::new(),
            engine_query: None,
            vault: None,
            has_vault: Vault::exists(),
            reveal: 0,
            capture: String::new(),
            editing: String::new(),
            edit: false,
        }
    }

    fn tab(&mut self, id: u32) -> Option<&mut Tab> {
        self.tabs.iter_mut().chain(&mut self.docked).find(|t| t.info.id == id)
    }

    fn current(&mut self) -> Option<&mut Tab> {
        self.tab(self.active)
    }

    fn browser(&self) -> Option<Browser> {
        self.tabs.iter().find(|t| t.info.id == self.active)?.browser.clone()
    }

    fn host(&self) -> Option<BrowserHost> {
        self.browser()?.host()
    }

    // ------------------------------------------------------------ événements

    fn handle(&mut self, event: Ev) {
        match event {
            Ev::Ready(urls) => {
                self.urls.extend(urls);
                register_scheme_handler_factory(Some(&SCHEME.into()), None, Some(&mut Factory::new()));
                let frameless = !self.store.config.native_frame;
                window_create_top_level(Some(&mut MainWindow::new(frameless)));
                later(Ev::Tick, 60_000);
                for origin in std::mem::take(&mut self.store.config.once) {
                    self.unset_site(&origin);
                }
                self.apply_prefs();
                self.timer(); // une séance a pu finir pendant que Ferrox était fermé
            }
            Ev::Window(window) => self.build(window),
            Ev::Created(id, browser) => {
                if let Some(ui) = self.ui(id) {
                    ui.browser = Some(browser);
                    return;
                }
                if let Some(tab) = self.tab(id) {
                    if let Some(host) = browser.host().filter(|_| tab.info.muted) {
                        host.set_audio_muted(1);
                    }
                    tab.browser = Some(browser);
                }
            }
            Ev::Closing(id) => self.remove(id),
            Ev::Popup(opener, id, background, view) => {
                let private = self.tab(opener).is_some_and(|t| t.info.private);
                let mut tab = Tab::new(id, "");
                tab.info.private = private;
                tab.info.asleep = false;
                if let Some(content) = &self.content {
                    content.add_child_view(Some(&mut View::from(&view)));
                    view.set_visible(0);
                }
                tab.view = Some(view);
                self.insert(tab, Some(opener));
                if !background {
                    self.activate(id);
                }
            }
            Ev::Ui(browser, msg) => self.message(browser, msg),
            Ev::Act(action) => self.act(action),
            Ev::Open(from, url, background) => {
                let private = self.tab(from).is_some_and(|t| t.info.private);
                self.open(&url, private, background, Some(from));
            }
            Ev::Search(from, text) => {
                let private = self.tab(from).is_some_and(|t| t.info.private);
                let url = nav::search(&self.store.config, text.trim());
                self.open(&url, private, false, Some(from));
            }
            Ev::Copy(text) => run(self.top.browser.as_ref(), &format!("F.copy({})", json(&text))),
            Ev::Address(id, url) => self.address(id, url),
            Ev::Title(id, title) => {
                let Some(tab) = self.tab(id) else { return };
                if tab.error.is_some() {
                    return;
                }
                // CEF annonce d'abord l'adresse comme titre : sans intérêt.
                let title = if nav::short(&tab.info.url) == nav::short(&title) { String::new() } else { title };
                tab.info.title.clone_from(&title);
                let (url, private) = (tab.info.url.clone(), tab.info.private);
                if let Some(visit) = self.store.history.get_mut(&url).filter(|_| !private && !title.is_empty()) {
                    visit.title = title;
                }
                self.save_soon();
            }
            Ev::Icon(id, icon) => {
                if let Some(tab) = self.tab(id) {
                    tab.info.icon = icon;
                }
            }
            Ev::Loading(id, loading, back, forward) => {
                if let Some(tab) = self.tab(id) {
                    (tab.info.loading, tab.info.back, tab.info.forward) = (loading, back, forward);
                }
            }
            Ev::Failed(id, url, reason) => self.fail(id, url, reason),
            Ev::Crashed(id) => {
                if let Some(tab) = self.tab(id) {
                    let url = tab.info.url.clone();
                    self.fail(id, url, "la page s’est arrêtée de façon inattendue".into());
                } else if let Some(ui) = self.ui(id) {
                    ui.ready = false;
                    ui.sent.clear();
                    if let Some(browser) = &ui.browser {
                        browser.reload();
                    }
                }
            }
            Ev::Fullscreen(on) => self.set_fullscreen(on),
            Ev::Capture(id, on) => {
                if let Some(tab) = self.tab(id) {
                    tab.capture = on;
                }
            }
            Ev::Focused(id) => {
                if id != POP && !(id == TOP && self.popup == Popup::Suggestions) {
                    self.close_popup();
                }
            }
            Ev::Found(active, count) => {
                self.found = match (active, count) {
                    (_, 0) => "Aucun résultat".into(),
                    // Rien n'est encore désigné dans la page.
                    (0, n) => format!("{n} résultat{}", if n > 1 { "s" } else { "" }),
                    (at, n) => format!("{at} sur {n}"),
                };
            }
            Ev::Suggested(typed, web) => {
                // Réponse à une frappe dépassée, ou choix déjà en cours : ne pas bouger la liste.
                if self.omni.typed == typed && self.omni.selected.is_none() {
                    nav::add_web(&self.store.config, &mut self.omni.items, &typed, web);
                    self.show_suggestions();
                }
            }
            Ev::Download(tab, item, callback) => self.download(tab, item, callback),
            Ev::Offer(tab, offer) => self.offer(tab, offer),
            Ev::Handed(id, answer) => self.handed(id, answer),
            Ev::Prism(state) => self.prism_state(state),
            Ev::PrismPoll => self.poll_prism(),
            Ev::PrismSeen(there) => {
                if self.prism_there != there {
                    self.prism_there = there;
                    self.render_settings();
                }
            }
            Ev::Go(id, url) => self.go(id, &url),
            Ev::Upgraded(id, url) => {
                if let Some(tab) = self.tab(id) {
                    tab.plain = Some(url);
                }
            }
            Ev::Shut(id, url) => self.shut(id, url),
            Ev::Key(combo) => self.key(combo),
            Ev::Picked(purpose, path) => self.picked(purpose, path),
            Ev::Reading(text) => self.import_say(&text),
            Ev::Examined(name, found) => self.examined(name, found),
            Ev::Done(then) => then(self),
            Ev::City(city, body) => self.city(city, &body),
            Ev::Weather(city, weather) => self.weather(city, weather),
            Ev::Timer => self.timer(),
            Ev::Quiet => self.quiet(),
            Ev::Prefs => self.apply_prefs(),
            Ev::Permission(tab, id, origin, wants, callback) => match self.answered(tab, &origin, &wants) {
                Some(true) => callback.cont(PermissionRequestResult::ACCEPT),
                Some(false) => callback.cont(PermissionRequestResult::DENY),
                None => self.bands.push_back(Band::Permission(tab, id, origin, wants, callback)),
            },
            Ev::PermissionGone(id) => self.bands.retain(|b| !matches!(b, Band::Permission(_, i, ..) if *i == id)),
            Ev::Media(tab, origin, wants, bits, callback) => match self.answered(tab, &origin, &wants) {
                Some(true) => callback.cont(bits),
                Some(false) => callback.cancel(),
                None => self.bands.push_back(Band::Media(tab, origin, wants, bits, callback)),
            },
            Ev::Auth(tab, host, callback) => {
                self.bands.push_front(Band::Auth(tab, host, String::new(), String::new(), callback));
                if tab == self.active {
                    self.top.focus("auth-nom");
                }
            }
            Ev::DragRegions(regions) => {
                if let Some(window) = &self.window {
                    window.set_draggable_regions(Some(&regions));
                }
            }
            Ev::Relaunch(urls) => {
                let Some(window) = &self.window else {
                    // macOS transmet l'adresse de lancement avant que la fenêtre n'existe.
                    self.urls.extend(urls);
                    return;
                };
                window.restore();
                window.activate();
                let urls = if urls.is_empty() { vec![NEWTAB.into()] } else { urls };
                for url in urls {
                    self.open(&url, false, false, None);
                }
            }
            Ev::Resized => self.close_popup(),
            Ev::ToastOver(number) => {
                if self.popup == Popup::Toast && self.toasts == number {
                    self.close_popup();
                }
            }
            Ev::Save => {
                self.saving = false;
                self.save();
            }
            Ev::Tick => {
                self.probe_idle();
                self.close_brief();
                self.turn_home();
                self.turn_wall();
                self.ask_weather();
                self.spend();
                self.tally();
                self.fetch_list(false);
                later(Ev::Tick, 60_000);
            }
            Ev::Tally => self.tally(),
            Ev::Pulse => {
                self.pulsing = false;
                self.pulse();
            }
        }
    }

    /// Réponse déjà donnée à ce site. Un onglet privé redemande toujours.
    fn answered(&mut self, tab: u32, origin: &str, wants: &str) -> Option<bool> {
        let private = self.tab(tab).is_none_or(|t| t.info.private);
        let answers = self.store.config.sites.get(origin.trim_end_matches('/')).filter(|_| !private)?;
        answers.get(wants).copied()
    }

    /// Retient la réponse, sauf pour un partage d'écran, à redemander chaque fois.
    fn remember_answer(&mut self, tab: u32, origin: &str, wants: String, yes: bool) {
        let once = self.once.iter().any(|(t, o)| *t == tab && o == origin);
        if !once
            && self.tab(tab).is_some_and(|t| !t.info.private)
            && !wants.contains("écran")
            && !wants.contains("son de")
        {
            self.store.config.sites.entry(origin.trim_end_matches('/').into()).or_default().insert(wants, yes);
            self.save_soon();
        }
    }

    /// Réglages de Chromium lui-même.
    fn apply_prefs(&self) {
        let config = &self.store.config;
        for context in [request_context_get_global_context(), self.private.clone()].into_iter().flatten() {
            let set = |name: &str, fill: &dyn Fn(&Value)| {
                if let Some(mut value) = value_create() {
                    fill(&value);
                    let mut error = CefString::from(""); // `default()` donnerait un pointeur nul, que CEF refuse
                    if context.set_preference(Some(&name.into()), Some(&mut value), Some(&mut error)) == 0 {
                        eprintln!("Réglage {name} refusé par Chromium : {error}");
                    }
                }
            };
            set("enable_do_not_track", &|v| _ = v.set_bool(config.do_not_track.into()));
            set("profile.cookie_controls_mode", &|v| _ = v.set_int(config.block_cookies.into()));
        }
    }

    fn ui(&mut self, id: u32) -> Option<&mut Ui> {
        match id {
            TOP => Some(&mut self.top),
            SIDE => Some(&mut self.side),
            POP => Some(&mut self.pop),
            _ => None,
        }
    }

    // ------------------------------------------------------------ fenêtre

    fn build(&mut self, window: Window) {
        let layout = |panel: &Panel, horizontal: i32| {
            panel.set_to_box_layout(Some(&BoxLayoutSettings {
                horizontal,
                cross_axis_alignment: AxisAlignment::STRETCH,
                ..Default::default()
            }))
        };
        let icon = image_create();
        if let Some(mut icon) = icon {
            icon.add_png(1.0, Some(include_bytes!("../assets/icone-256.png")));
            window.set_window_icon(Some(&mut icon));
            window.set_window_app_icon(Some(&mut icon));
        }
        // Dans la barre des tâches, rien d'autre ne distingue deux profils ouverts.
        let title = if profiles::current() == 0 { "Ferrox".into() } else { format!("Ferrox, {}", profiles::name()) };
        window.set_title(Some(&title.as_str().into()));
        let (Some(middle), Some(content)) = (panel_create(None), panel_create(None)) else { return };
        content.set_to_fill_layout();
        self.top.view = interface(TOP, "haut");
        let root = Panel::from(&window);
        let rows = layout(&root, 0);
        if let Some(top) = &self.top.view {
            window.add_child_view(Some(&mut View::from(top)));
        }
        window.add_child_view(Some(&mut View::from(&middle)));
        if let Some(rows) = rows {
            rows.set_flex_for_view(Some(&mut View::from(&middle)), 1);
        }
        middle.add_child_view(Some(&mut View::from(&content)));
        if let Some(columns) = layout(&middle, 1) {
            columns.set_flex_for_view(Some(&mut View::from(&content)), 1);
        }
        self.dock = panel_create(Some(&mut Dock::new()));
        if let Some(dock) = &self.dock {
            dock.set_to_fill_layout();
            middle.add_child_view(Some(&mut View::from(dock)));
        }
        self.pop.view = interface(POP, "pop");
        if let Some(pop) = &self.pop.view {
            self.overlay = window.add_overlay_view(Some(&mut View::from(pop)), DockingMode::CUSTOM, 0);
        }
        (self.middle, self.content) = (Some(middle), Some(content));
        self.window = Some(window.clone());
        self.paint_views();
        self.lay_out();
        self.sync_dark_mode();
        window.show();
        self.restore();
    }

    fn restore(&mut self) {
        let mut session = std::mem::take(&mut self.store.session);
        self.store.session.closed = std::mem::take(&mut session.closed);
        self.store.session.kept = std::mem::take(&mut session.kept);
        if self.store.config.restore {
            for saved in &session.tabs {
                let mut tab = Tab::new(NEXT_ID.fetch_add(1, Relaxed), &saved.url);
                tab.info.title.clone_from(&saved.title);
                (tab.info.pinned, tab.info.group, tab.info.space) = (saved.pinned, saved.group, saved.space);
                if saved.seen > 0 {
                    tab.seen = saved.seen;
                }
                self.tabs.push(tab);
            }
            self.groups = session.groups;
        }
        self.spaces = session.spaces;
        for tab in &mut self.tabs {
            if !self.spaces.iter().any(|s| s.id == tab.info.space) {
                tab.info.space = 0;
            }
        }
        let first = self.tabs.get(session.active).or(self.tabs.first()).map(|t| t.info.id);
        self.arrange();
        let urls = std::mem::take(&mut self.urls);
        if let Some(id) = first.filter(|_| urls.is_empty()) {
            self.activate(id);
        }
        for url in &urls {
            self.open(url, false, false, None);
        }
        const WEEK: u64 = 7 * 86_400;
        if let Some(text) = engine::warning(now()).filter(|_| now() > self.store.config.engine_seen + WEEK) {
            self.bands.push_back(Band::Engine(text));
        }
        if !self.store.config.welcomed {
            self.open("ferrox://welcome/", false, false, None);
        } else if self.tabs.is_empty() {
            self.open(&self.home(), false, false, None);
        }
    }

    /// Couleur de fond des vues avant le premier rendu : évite l'éclair blanc au démarrage.
    fn paint_views(&self) {
        let theme = self.store.config.current_theme();
        let argb = |hex: &str| rgb(hex).map_or(0xFFFF_FFFF, |[r, g, b]| u32::from_be_bytes([255, r, g, b]));
        for (ui, color) in [(&self.top, &theme.frame), (&self.side, &theme.frame), (&self.pop, &theme.bar)] {
            if let Some(view) = &ui.view {
                view.set_background_color(argb(color));
            }
        }
        for panel in [&self.middle, &self.content, &self.dock].into_iter().flatten() {
            panel.set_background_color(argb(&theme.bar));
        }
        if let Some(window) = &self.window {
            window.set_background_color(argb(&theme.bar));
        }
    }

    fn sync_dark_mode(&self) {
        let config = &self.store.config;
        let variant = match config.current_theme().is_dark() {
            _ if config.auto_theme => ColorVariant::SYSTEM,
            true => ColorVariant::DARK,
            false => ColorVariant::LIGHT,
        };
        for context in [request_context_get_global_context(), self.private.clone()].into_iter().flatten() {
            context.set_chrome_color_scheme(variant, 0);
        }
    }

    fn lay_out(&mut self) {
        let config = &self.store.config;
        let mut height = view::tabs_h(config) + view::bar_h(config);
        height += if view::shows_marks(config, &self.store.bookmarks) { view::MARKS_H } else { 0 };
        height += if self.band().is_some() { view::BAND_H } else { 0 };
        let side = config.side_tabs;
        if side && self.side.view.is_none() {
            self.side.view = interface(SIDE, "cote");
            if let (Some(middle), Some(view)) = (&self.middle, &self.side.view) {
                middle.add_child_view_at(Some(&mut View::from(view)), 0);
            }
            self.paint_views();
        }
        let resized = TOP_H.swap(height, Relaxed) != height;
        if let Some(top) = &self.top.view {
            top.set_visible((!self.fullscreen).into());
            if resized {
                top.invalidate_layout();
            }
        }
        if let Some(view) = &self.side.view {
            view.set_visible((side && !self.fullscreen).into());
        }
        if let Some(dock) = &self.dock {
            dock.set_visible((self.panel != 0 && !self.fullscreen).into());
            if PANEL_W.swap(self.store.config.panel_width, Relaxed) != self.store.config.panel_width {
                dock.invalidate_layout();
            }
        }
        if let Some(window) = &self.window {
            window.layout();
        }
    }

    fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        FULLSCREEN.store(on, Relaxed);
        if let Some(window) = &self.window {
            window.set_fullscreen(on.into());
        }
        self.lay_out();
    }

    // ------------------------------------------------------------ onglets

    fn home(&self) -> String {
        let home = &self.store.config.home;
        if home.trim().is_empty() { NEWTAB.into() } else { nav::resolve(&self.store.config, home) }
    }

    fn insert(&mut self, mut tab: Tab, after: Option<u32>) {
        self.leaving = false;
        tab.info.space = self.space;
        let at = after.and_then(|id| self.tabs.iter().position(|t| t.info.id == id));
        if let Some(at) = at {
            (tab.info.space, tab.info.group) = (self.tabs[at].info.space, self.tabs[at].info.group);
        }
        self.tabs.insert(at.map_or(self.tabs.len(), |i| i + 1), tab);
        self.arrange();
    }

    fn open(&mut self, url: &str, private: bool, background: bool, after: Option<u32>) {
        let id = NEXT_ID.fetch_add(1, Relaxed);
        let mut tab = Tab::new(id, url);
        tab.info.private = private;
        self.insert(tab, after);
        if background {
            self.wake(id);
        } else {
            self.activate(id);
        }
    }

    /// Crée le navigateur d'un onglet qui n'en a pas (nouveau, restauré ou en veille).
    fn wake(&mut self, id: u32) {
        let docked = self.docked.iter().any(|t| t.info.id == id);
        let Some(content) = (if docked { self.dock.clone() } else { self.content.clone() }) else { return };
        let Some(tab) = self.tab(id).filter(|t| t.view.is_none()) else { return };
        let (url, private) = (tab.info.url.clone(), tab.info.private);
        if private && self.private.is_none() {
            // Sans dossier de cache, tout reste en mémoire et disparaît avec le contexte.
            let context =
                request_context_create_context(Some(&RequestContextSettings::default()), Some(&mut Prefs::new()));
            if let Some(context) = &context {
                context.register_scheme_handler_factory(Some(&SCHEME.into()), None, Some(&mut Factory::new()));
            }
            self.private = context;
            self.sync_dark_mode();
        }
        let mut context = self.private.clone().filter(|_| private);
        if private && context.is_none() {
            return; // plutôt rien qu'un onglet « privé » qui ne l'est pas
        }
        let view = browser_view_create(
            Some(&mut TabClient::new(id)),
            Some(&url.as_str().into()),
            Some(&BrowserSettings::default()),
            None,
            context.as_mut(),
            Some(&mut TabView::new(id)),
        );
        if let Some(view) = view {
            content.add_child_view(Some(&mut View::from(&view)));
            view.set_visible(0);
            if let Some(tab) = self.tab(id) {
                tab.view = Some(view);
                tab.info.asleep = false;
            }
        }
    }

    fn activate(&mut self, id: u32) {
        self.wake(id);
        self.close_popup();
        if self.active != id {
            self.close_find();
        }
        if let Some(old) = self.current() {
            (old.used, old.seen) = (Instant::now(), now());
        }
        self.active = id;
        if let Some(space) = self.current().map(|t| t.info.space) {
            self.space = space;
        }
        for tab in &self.tabs {
            if let Some(view) = &tab.view {
                view.set_visible((tab.info.id == id).into());
            }
        }
        if let Some(content) = &self.content {
            content.layout();
        }
        self.save_soon();
        let Some(tab) = self.current() else { return };
        (tab.used, tab.seen) = (Instant::now(), now());
        let blank = tab.page() == Some("newtab");
        let view = tab.view.clone();
        self.pulse();
        self.show_url(true);
        if blank {
            self.top.focus("url");
        } else if let Some(view) = view {
            view.request_focus();
        }
    }

    fn show_url(&mut self, force: bool) {
        let url = self.current().map(|t| t.info.shown_url().to_owned()).unwrap_or_default();
        run(self.top.browser.as_ref(), &format!("F.url({},{force})", json(&url)));
    }

    /// Montre une page dans le panneau, ou le replie si elle y est déjà. Repliée, elle continue : musique,
    /// messages. Seul « Fermer » la décharge.
    fn show_panel(&mut self, url: &str) {
        let known = self.docked.iter().find(|t| t.origin == url).map(|t| t.info.id);
        let id = known.unwrap_or_else(|| {
            let id = NEXT_ID.fetch_add(1, Relaxed);
            let mut tab = Tab::new(id, url);
            (tab.docked, tab.origin) = (true, url.into());
            self.docked.push(tab);
            id
        });
        self.panel = if self.panel == id { 0 } else { id };
        self.wake(id);
        for tab in &self.docked {
            if let Some(view) = &tab.view {
                view.set_visible((tab.info.id == self.panel).into());
            }
        }
        self.lay_out();
        let shown = self.panel != 0;
        match self.tab(id).and_then(|t| t.view.clone()).filter(|_| shown) {
            Some(view) => view.request_focus(),
            None => self.focus_page_view(),
        }
    }

    /// Fermeture demandée : la page peut encore la refuser (formulaire non envoyé).
    fn close(&mut self, id: u32) {
        match self.tab(id).map(|t| t.browser.as_ref().and_then(ImplBrowser::host)) {
            Some(Some(host)) => host.close_browser(0),
            Some(None) => self.remove(id),
            None => {}
        }
    }

    fn remove(&mut self, id: u32) {
        let place = |tabs: &[Tab]| tabs.iter().position(|t| t.info.id == id);
        let (index, tab) = match (place(&self.tabs), place(&self.docked)) {
            (Some(index), _) => (index, self.tabs.remove(index)),
            (_, Some(index)) => (index, self.docked.remove(index)),
            _ => return,
        };
        let docked = tab.docked;
        self.detach(&tab);
        self.bands.retain(|b| b.tab() != id);
        self.tally();
        self.blocked.remove(&id);
        self.end_once(id, "");
        if self.panel == id {
            self.panel = 0;
        }
        if !docked && !tab.info.private && !tab.info.url.is_empty() && tab.info.url != NEWTAB && !self.leaving {
            let closed = &mut self.store.session.closed;
            closed.push(Closed {
                url: tab.info.url.clone(),
                title: tab.info.title.clone(),
                when: now(),
                group: tab.info.group,
                space: tab.info.space,
            });
            if closed.len() > MAX_CLOSED {
                closed.remove(0);
            }
        }
        let tab_space = tab.info.space;
        drop(tab);
        if !self.tabs.iter().any(|t| t.info.private) {
            self.private = None;
        }
        if self.tabs.is_empty() && !self.docked.is_empty() {
            // Plus d'onglet : les panneaux partent d'abord, la fenêtre se ferme avec le dernier.
            self.save();
            self.leaving = true;
            for host in self.docked.iter().filter_map(|t| t.browser.as_ref().and_then(ImplBrowser::host)) {
                host.close_browser(1);
            }
            self.docked.retain(|t| t.browser.is_some());
        }
        if self.tabs.is_empty() && self.docked.is_empty() {
            self.save();
            QUITTING.store(true, Relaxed);
            // La fenêtre ne détruit pas d'elle-même le navigateur de l'incrustation.
            if let Some(overlay) = self.overlay.take() {
                overlay.destroy();
            }
            self.pop = Ui::default();
            if let Some(window) = &self.window {
                window.close();
            }
        } else if !docked && self.active == id && !self.leaving {
            // Le voisin de droite, sinon celui de gauche, en restant si possible dans le même espace.
            let near = |t: &&Tab| t.info.space == tab_space;
            let next = self.tabs[index..].iter().find(near).or(self.tabs[..index].iter().rev().find(near));
            let next = next.unwrap_or(&self.tabs[index.min(self.tabs.len() - 1)]).info.id;
            self.activate(next);
        }
        self.arrange();
    }

    /// Rouvre un onglet fermé dans son espace et son groupe, s'ils existent encore.
    fn reopen(&mut self, at: usize) {
        if at >= self.store.session.closed.len() {
            return;
        }
        let old = self.store.session.closed.remove(at);
        if old.space == 0 || self.spaces.iter().any(|s| s.id == old.space) {
            self.space = old.space;
        }
        self.open(&old.url, false, false, Some(self.active));
        if self.groups.iter().any(|g| g.id == old.group) {
            let active = self.active;
            if let Some(tab) = self.tab(active) {
                tab.info.group = old.group;
            }
            self.arrange();
        }
        self.render_pages("history");
        self.save_soon();
    }

    fn detach(&self, tab: &Tab) {
        let content = if tab.docked { &self.dock } else { &self.content };
        if let (Some(content), Some(view)) = (content, &tab.view) {
            content.remove_child_view(Some(&mut View::from(view)));
        }
    }

    fn quit(&mut self) {
        if self.leaving {
            return;
        }
        self.save();
        _ = self.store.flush(); // le système peut tuer Ferrox avant la fin de la fermeture
        self.leaving = true;
        let ids: Vec<u32> = self.tabs.iter().chain(&self.docked).map(|t| t.info.id).collect();
        for id in ids {
            self.close(id);
        }
    }

    fn cycle(&mut self, step: usize) {
        let list: Vec<u32> = self.visible().map(|t| t.info.id).collect();
        if let Some(index) = list.iter().position(|id| *id == self.active) {
            self.activate(list[(index + step) % list.len()]);
        }
    }

    // Mise en veille : on demande à la page si elle est vraiment inactive avant de la décharger.

    fn probe_idle(&mut self) {
        let limit = Duration::from_secs(u64::from(self.store.config.sleep_minutes) * 60);
        if limit.is_zero() {
            return;
        }
        let active = self.active;
        let idle = |t: &&mut Tab| {
            let awake = self.store.config.rules.get(shield::site(&t.info.url)).is_some_and(|r| r.awake);
            t.info.id != active
                && !t.info.loading
                && !t.capture
                && !t.info.private
                && !awake
                && t.used.elapsed() >= limit
        };
        for tab in self.tabs.iter_mut().filter(idle) {
            let id = tab.info.id;
            tab.evaluate(include_str!("../assets/inactif.js"), move |app, value| {
                if value == true {
                    app.sleep(id);
                }
            });
        }
    }

    /// Un onglet temporaire se ferme une demi-heure après qu'on l'a quitté.
    fn close_brief(&mut self) {
        let limit = now().saturating_sub(30 * 60);
        let over = |t: &&Tab| t.info.brief && t.info.id != self.active && t.seen < limit && !t.capture;
        let ids: Vec<u32> = self.tabs.iter().filter(over).map(|t| t.info.id).collect();
        ids.into_iter().for_each(|id| self.close(id));
    }

    fn sleep(&mut self, id: u32) {
        if id == self.active {
            return;
        }
        let Some(index) = self.tabs.iter().position(|t| t.info.id == id) else { return };
        self.detach(&self.tabs[index]);
        let tab = &mut self.tabs[index];
        (tab.view, tab.browser, tab.probe) = (None, None, None);
        tab.info.asleep = true;
        (tab.info.back, tab.info.forward) = (false, false);
    }

    // ------------------------------------------------------------ navigation

    fn go(&mut self, id: u32, url: &str) {
        self.wake(id);
        let Some(tab) = self.tab(id) else { return };
        tab.error = None;
        if let Some(frame) = tab.browser.as_ref().and_then(ImplBrowser::main_frame) {
            frame.load_url(Some(&url.into()));
        } else {
            // Navigateur encore en création : il chargera l'adresse voulue une fois recréé.
            tab.info.url = url.into();
        }
        let view = tab.view.clone().filter(|_| id == self.active);
        if let Some(view) = view {
            view.request_focus();
        }
    }

    fn address(&mut self, id: u32, url: String) {
        self.tally();
        self.blocked.remove(&id);
        let Some(tab) = self.tab(id) else { return };
        if url.starts_with("ferrox://error") {
            // L'adresse qui a échoué reste affichée, pour pouvoir la corriger.
            tab.error_shown = true;
            if let Some((failed, _)) = &tab.error {
                tab.info.url.clone_from(failed);
            }
            self.render_tab(id);
            return;
        }
        if !tab.error_shown && tab.error.as_ref().is_some_and(|(failed, _)| *failed == url) {
            return; // Chromium annonce parfois l'adresse en échec après l'échec lui-même
        }
        if tab.info.url != url {
            tab.info.icon.clear();
            tab.info.title.clear();
        }
        tab.error = None;
        tab.plain = None;
        tab.info.url.clone_from(&url);
        let private = tab.info.private;
        let mute = CONFIG.read().expect("réglages").rules.get(shield::site(&url)).is_some_and(|r| r.mute);
        if mute && !private && !tab.info.muted {
            tab.info.muted = true;
            if let Some(host) = tab.browser.as_ref().and_then(ImplBrowser::host) {
                host.set_audio_muted(1);
            }
        }
        self.end_once(id, &url);
        if !private && (url.starts_with("https://") || url.starts_with("http://")) {
            self.store.visit(&url);
        }
        self.bands.retain(|b| b.tab() != id || matches!(b, Band::Auth(..)));
        self.save_soon();
        if id == self.active {
            self.show_url(false);
        }
        self.render_tab(id);
    }

    fn fail(&mut self, id: u32, url: String, reason: String) {
        let Some(tab) = self.tab(id) else { return };
        tab.info.url.clone_from(&url);
        tab.info.title = "Page indisponible".into();
        tab.error = Some((url, reason));
        tab.error_shown = false;
        if let Some(frame) = tab.browser.as_ref().and_then(ImplBrowser::main_frame) {
            frame.load_url(Some(&"ferrox://error/".into()));
        }
    }

    fn page(&mut self, name: &str) {
        let url = format!("ferrox://{name}/");
        match self.tabs.iter().find(|t| t.page() == Some(name)).map(|t| t.info.id) {
            Some(id) => self.activate(id),
            None => self.open(&url, false, false, Some(self.active)),
        }
    }

    // ------------------------------------------------------------ rendu

    fn band(&self) -> Option<&Band> {
        self.bands.iter().find(|b| b.tab() == self.active || b.tab() == 0 || b.tab() == self.panel)
    }

    fn refresh(&mut self) {
        if self.window.is_none() {
            return;
        }
        self.lay_out();
        let config = &self.store.config;
        let blank = TabInfo::default();
        let current = self.tabs.iter().find(|t| t.info.id == self.active).map_or(&blank, |t| &t.info);
        // Pas `visible` : il emprunterait toute l'application.
        let infos: Vec<&TabInfo> = self.tabs.iter().map(|t| &t.info).filter(|t| t.space == self.space).collect();
        let running: Vec<i32> = self.downloads.iter().filter(|(d, _)| d.active()).map(|(d, _)| d.percent()).collect();
        let bar = Bar {
            progress: match running.len() {
                0 => self.fresh.then_some(100),
                n => Some(running.iter().sum::<i32>() / n as i32),
            },
            playing: self.live.playing,
            working: self.store.focus.working(),
        };
        let band = match self.band() {
            None => String::new(),
            Some(Band::Find(_)) => view::find_band(),
            Some(Band::Permission(_, _, origin, wants, _) | Band::Media(_, origin, wants, ..)) => {
                view::permission_band(origin, wants)
            }
            Some(Band::Auth(_, host, ..)) => view::auth_band(host),
            Some(Band::Phase(_, phase, next)) => view::phase_band(*phase, *next),
            Some(Band::Engine(text)) => view::engine_band(text),
        };
        let mut star = view::star(self.store.is_bookmarked(&current.url));
        if self.has_vault && current.url.starts_with("http") {
            star = view::tool("remplir", "cle", "Remplir avec un mot de passe enregistré", true) + &star;
        }
        let mut top = vec![
            ("rangee", view::tab_row(config, &infos, self.active, &self.groups, &self.spaces, self.space)),
            ("nav", view::toolbar(config, current, &bar, true)),
            ("etat", view::security(current, self.blocked.get(&self.active).map_or(0, |c| c.values().sum()))),
            ("etoile", star),
            ("outils", view::toolbar(config, current, &bar, false)),
            ("favoris", view::bookmarks_bar(config, &self.store.bookmarks)),
        ];
        // « trouves » vit dans le bandeau : le recréer l'efface, il faut donc le renvoyer.
        if self.top.sent.get("bandeau") != Some(&band) {
            self.top.sent.remove("trouves");
        }
        top.push(("bandeau", band));
        let side =
            config.side_tabs.then(|| view::tab_column(&infos, self.active, &self.groups, &self.spaces, self.space));
        self.top.push(top);
        self.top.push(vec![("trouves", self.found.clone())]);
        if let Some(side) = side {
            self.side.push(vec![("colonne", side)]);
        }
        match self.popup {
            Popup::Closed => {}
            Popup::Toast => self.pop.push(vec![("pop", self.toast.clone())]),
            Popup::Suggestions => {
                self.pop.push(vec![("pop", view::suggestions(&self.omni.items, self.omni.selected))]);
            }
            Popup::Menu => {
                let html = self.menu().html;
                self.pop.push(vec![("pop", html)]);
            }
        }
    }

    /// `with_panel` : redessiner aussi le panneau de la page Nouvel onglet. Pas pendant un réglage :
    /// cela remplacerait le curseur que l'utilisateur est en train de déplacer.
    fn render(&self, tab: &Tab, with_panel: bool) {
        let html = match tab.page() {
            _ if tab.error.is_some() => {
                let (url, reason) = tab.error.as_ref().expect("vérifié");
                view::error(url, reason, tab.plain.is_some() && self.store.config.https_only)
            }
            Some("newtab") => crate::widgets::page(&self.store, &self.live, tab.info.private),
            Some("settings") => settings::settings(&self.store, &self.facts()),
            Some("welcome") => settings::welcome(&self.store, &self.facts()),
            Some("passwords") => match &self.vault {
                Some(vault) => settings::passwords(vault, self.reveal),
                None => return,
            },
            Some("focus") => self.focus_page(tab),
            Some("history") => view::history(&self.store),
            Some("bookmarks") => view::bookmarks(&self.store),
            Some("notes") => view::notes(&self.store.focus.notes),
            Some("downloads") => self.downloads_page(),
            Some("tableau") => self.dashboard(),
            _ => return,
        };
        let mut regions = HashMap::from([("contenu", html)]);
        if with_panel && tab.page() == Some("newtab") && !tab.info.private {
            regions.insert("panneau", settings::panel(&self.store.config));
        }
        run_in_tab(tab, &format!("window.F?.patch({})", json(&regions)));
    }

    fn facts(&self) -> Facts {
        Facts {
            sources: self.sources.clone(),
            extensions: ext::list(&self.store.config.extensions),
            loaded: extensions().into(),
            prism: self.prism_there,
            engine: engine::version(),
            engine_warning: engine::warning(now()).unwrap_or_default(),
            engine_said: self.engine_said.clone(),
            copies: archive::copies(data_dir()),
            blocked: shield::BLOCKED.load(Relaxed),
            list_said: self.list_said.clone(),
            profiles: profiles::list(base_dir()),
            profile_said: self.profile_said.clone(),
            capture: self.capture.clone(),
            editing: self.editing.clone(),
        }
    }

    /// Appelé quand la page est prête et quand le moteur l'a adoptée : l'ordre des deux varie.
    fn render_tab(&self, id: u32) {
        if let Some(tab) = self.tabs.iter().chain(&self.docked).find(|t| t.info.id == id) {
            self.render(tab, true);
            if matches!(tab.page(), Some("settings" | "welcome")) {
                background(import::sources, |app, sources| {
                    if app.sources != sources {
                        app.sources = sources;
                        app.render_settings();
                    }
                });
            }
        }
    }

    fn render_pages(&self, name: &str) {
        for tab in self.tabs.iter().chain(&self.docked).filter(|t| t.page() == Some(name)) {
            self.render(tab, false);
        }
    }

    fn render_settings(&self) {
        for tab in self.tabs.iter().filter(|t| matches!(t.page(), Some("settings" | "newtab" | "welcome"))) {
            self.render(tab, true);
        }
    }

    /// Répercute un changement de réglage partout, sans recharger quoi que ce soit.
    fn restyle(&mut self) {
        let config = &self.store.config;
        CONFIG.write().expect("réglages").clone_from(config);
        let script = |view: &str| {
            let dressed = if view == "newtab" { homes::dressed(config) } else { Cow::Borrowed(config) };
            let css = view::css(&dressed, view != "settings");
            format!("F.css({},{})", json(&css), json(&view::classes(config, view)))
        };
        for (ui, name) in [(&self.top, "haut"), (&self.side, "cote"), (&self.pop, "pop")] {
            run(ui.browser.as_ref(), &script(name));
        }
        for tab in self.tabs.iter().chain(&self.docked) {
            if let Some(name) = tab.page().filter(|p| is_page(p)) {
                run_in_tab(tab, &script(name));
            }
        }
        self.paint_views();
        self.sync_dark_mode();
        self.render_pages("newtab");
        self.save_soon();
    }

    fn update_settings(&self, regions: &[(&str, String)]) {
        let regions: HashMap<_, _> = regions.iter().map(|(id, html)| (*id, html)).collect();
        for tab in self.tabs.iter().filter(|t| matches!(t.page(), Some("settings" | "newtab" | "welcome"))) {
            run_in_tab(tab, &format!("F.patch({})", json(&regions)));
        }
    }

    // ------------------------------------------------------------ surgissant

    fn show_suggestions(&mut self) {
        if let Some(page) = self.omni.page {
            self.patch_tab(page, "propositions", &view::suggestions(&self.omni.items, None));
        } else if self.omni.items.is_empty() {
            self.close_popup();
        } else {
            let (x, y, width) = self.omni.place;
            self.show_popup(Popup::Suggestions, x, y, width, self.omni.items.len() as i32 * view::ROW_H + 12);
        }
    }

    fn show_history(&self) {
        let html = view::history_list(&self.store, &self.history.0, self.history.1);
        for tab in self.tabs.iter().filter(|t| t.page() == Some("history")) {
            self.patch_tab(tab.info.id, "liste", &html);
        }
    }

    fn focus_page_view(&mut self) {
        if let Some(view) = self.current().and_then(|t| t.view.clone()) {
            view.request_focus();
        }
    }

    fn show_popup(&mut self, kind: Popup, x: i32, y: i32, width: i32, height: i32) {
        MENU.store(kind == Popup::Menu, Relaxed);
        self.popup = kind;
        if let Some(overlay) = &self.overlay {
            overlay.set_bounds(Some(&Rect { x, y, width, height }));
            overlay.set_visible(1);
        }
    }

    /// Montre un message en bas à droite pendant quelques secondes, sans prendre le clavier ni gêner un menu ouvert.
    /// `button` : action, valeur et libellé.
    fn say(&mut self, image: &str, text: &str, button: Option<(&str, &str, &str)>) {
        if !matches!(self.popup, Popup::Closed | Popup::Toast) || FULLSCREEN.load(Relaxed) {
            return;
        }
        let Some(area) = self.window.as_ref().map(|w| w.bounds()) else { return };
        self.toast = view::toast(image, text, button);
        self.toasts += 1;
        let (width, height) = (360.min(area.width - 24), 64);
        self.show_popup(Popup::Toast, area.width - width - 16, area.height - height - 16, width, height);
        later(Ev::ToastOver(self.toasts), 6_000);
    }

    fn close_popup(&mut self) {
        if self.popup != Popup::Closed {
            MENU.store(false, Relaxed);
            self.popup = Popup::Closed;
            self.omni = Omni::default();
            if let Some(overlay) = &self.overlay {
                overlay.set_visible(0);
            }
        }
    }

    fn close_find(&mut self) {
        let before = self.bands.len();
        self.bands.retain(|b| !matches!(b, Band::Find(_)));
        if self.bands.len() != before {
            self.found.clear();
            if let Some(host) = self.host() {
                host.stop_finding(1);
            }
        }
    }

    fn find(&mut self, forward: bool, next: bool) {
        let text = self.bands.iter().find_map(|b| if let Band::Find(text) = b { Some(text.clone()) } else { None });
        let (Some(text), Some(host)) = (text, self.host()) else { return };
        if text.is_empty() {
            host.stop_finding(1);
            self.found.clear();
        } else {
            host.find(Some(&text.as_str().into()), forward.into(), 0, next.into());
        }
    }

    fn answer_band(&mut self, yes: bool) {
        let Some(index) = self.bands.iter().position(|b| b.tab() == self.active || b.tab() == 0) else { return };
        match self.bands.remove(index) {
            Some(Band::Find(text)) => {
                self.bands.insert(index, Band::Find(text));
                self.close_find();
            }
            Some(Band::Permission(tab, _, origin, wants, callback)) => {
                self.remember_answer(tab, &origin, wants, yes);
                callback.cont(if yes { PermissionRequestResult::ACCEPT } else { PermissionRequestResult::DENY });
            }
            Some(Band::Phase(widget, _, next)) => {
                if let Some(next) = next.filter(|_| yes) {
                    self.start_phase(widget, next);
                }
            }
            Some(Band::Engine(_)) => {
                self.store.config.engine_seen = now();
                self.save_soon();
                if yes {
                    self.page("settings");
                }
            }
            Some(Band::Media(tab, origin, wants, bits, callback)) => {
                self.remember_answer(tab, &origin, wants, yes);
                if yes {
                    callback.cont(bits);
                } else {
                    callback.cancel();
                }
            }
            Some(Band::Auth(_, _, user, password, callback)) => {
                if yes {
                    callback.cont(Some(&user.as_str().into()), Some(&password.as_str().into()));
                } else {
                    callback.cancel();
                }
            }
            None => {}
        }
        if let Some(view) = self.current().and_then(|t| t.view.clone()) {
            view.request_focus();
        }
    }

    // ------------------------------------------------------------ actions

    fn act(&mut self, action: &str) {
        let active = self.active;
        match action {
            "nouveau" => self.open(NEWTAB, false, false, None),
            "prive" => self.open(NEWTAB, true, false, None),
            "rouvrir" => {
                if let Some(last) = self.store.session.closed.len().checked_sub(1) {
                    self.reopen(last);
                }
            }
            "fermer-actif" => self.close(active),
            "onglet-apres" => self.cycle(1),
            "onglet-avant" => self.cycle(self.visible().count().max(1) - 1),
            "adresse" => self.top.focus("url"),
            "precedent" | "suivant" | "arreter" | "recharger" | "recharger-fort" => {
                let failed = self.current().and_then(|t| t.error.as_ref()).map(|e| e.0.clone());
                let Some(browser) = self.browser() else { return };
                match (action, failed) {
                    ("precedent", _) => browser.go_back(),
                    ("suivant", _) => browser.go_forward(),
                    ("arreter", _) => browser.stop_load(),
                    (_, Some(url)) => self.go(active, &url),
                    ("recharger", _) => browser.reload(),
                    _ => browser.reload_ignore_cache(),
                }
            }
            "accueil" => {
                let home = self.home();
                self.go(active, &home);
            }
            "favori" => {
                if let Some(info) = self.current().map(|t| t.info.clone()).filter(|i| !i.shown_url().is_empty()) {
                    self.store.toggle_bookmark(&info.url, info.label());
                    self.render_pages("bookmarks");
                    self.save_soon();
                }
            }
            "menu-fermer" => {
                self.close_popup();
                self.focus_page_view();
            }
            "bande-trouver" => {
                self.close_find();
                self.bands.push_front(Band::Find(String::new()));
                self.refresh();
                self.top.focus("trouver");
            }
            "trouver-apres" => self.find(true, true),
            "trouver-avant" => self.find(false, true),
            "imprimer" => {
                if let Some(host) = self.host() {
                    host.print();
                }
            }
            "zoom-plus" | "zoom-moins" | "zoom-zero" => {
                if let Some(host) = self.host() {
                    host.zoom(match action {
                        "zoom-plus" => ZoomCommand::IN,
                        "zoom-moins" => ZoomCommand::OUT,
                        _ => ZoomCommand::RESET,
                    });
                }
            }
            "outils-dev" => {
                if let Some(host) = self.host() {
                    if host.has_dev_tools() != 0 {
                        host.close_dev_tools();
                    } else {
                        host.show_dev_tools(None, None, None, None);
                    }
                }
            }
            "source" => {
                if let Some(url) = self.current().map(|t| t.info.url.clone()).filter(|u| u.starts_with("http")) {
                    self.open(&format!("view-source:{url}"), false, false, Some(active));
                }
            }
            "plein-ecran" => self.set_fullscreen(!self.fullscreen),
            "quitter-plein-ecran" => {
                if let Some(host) = self.host().filter(|h| h.is_fullscreen() != 0) {
                    host.exit_fullscreen(1);
                }
                self.set_fullscreen(false);
            }
            "reduire" => {
                if let Some(window) = &self.window {
                    window.minimize();
                }
            }
            "agrandir" => {
                if let Some(window) = &self.window {
                    if window.is_maximized() != 0 { window.restore() } else { window.maximize() }
                }
            }
            "dupliquer" => self.duplicate(active),
            "epingler" | "muet" => {
                let a = if action == "muet" { "onglet-muet" } else { "onglet-epingle" };
                self.tab_message(0, &Msg { a: a.into(), id: active, ..Msg::default() });
            }
            "fermer-autres" => self.close_others(active),
            "fermer-inactifs" => self.close_many(&self.unused(), "inactif depuis un jour"),
            "fermer-doubles" => self.close_many(&self.doubles(), "en double"),
            "tout-dormir" => {
                let awake = |t: &&Tab| t.info.id != active && !t.info.asleep && !t.capture && !t.info.private;
                let ids: Vec<u32> = self.tabs.iter().filter(awake).map(|t| t.info.id).collect();
                ids.iter().for_each(|id| self.sleep(*id));
                self.say("lune", &format!("{} onglets mis en veille.", ids.len()), None);
            }
            "capture" => self.capture_page(false),
            "capture-page" => self.capture_page(true),
            "copier-adresse" => {
                if let Some(url) = self.current().map(|t| t.info.url.clone()) {
                    emit(Ev::Copy(url));
                }
            }
            "commande" => {
                self.top.focus("url");
                run(
                    self.top.browser.as_ref(),
                    "{ const el = document.getElementById('url'); el.value = '>'; el.setSelectionRange(1, 1); \
                     el.dispatchEvent(new Event('input', { bubbles: true })); }",
                );
            }
            "onglets-cote" => {
                self.store.config.side_tabs = !self.store.config.side_tabs;
                self.restyle();
                self.render_settings();
            }
            "clair-sombre" => {
                let config = &mut self.store.config;
                let next = if config.current_theme().is_dark() { &config.theme_light } else { &config.theme_dark };
                config.theme = next.clone();
                config.auto_theme = false;
                self.restyle();
                self.render_settings();
            }
            "accueil-suivant" => {
                let config = &self.store.config;
                let at = config.homes.iter().position(|h| h.id == config.home_id).map_or(0, |n| n + 1);
                if let Some(id) = config.homes.get(at % config.homes.len().max(1)).map(|h| h.id) {
                    self.show_home(id);
                }
            }
            "fond-suivant" => self.next_wall(),
            "fond-precedent" => {
                if let Some(id) = self.store.config.last_wall() {
                    self.store.config.wall = id;
                    self.wall_turned = now();
                    self.home_changed(true);
                }
            }
            "ambiance" => self.toggle_sound(),
            "travail" => self.toggle_work(),
            "relancer" => self.relaunch(),
            "quitter" => self.quit(),
            "bande-une-fois" => {
                let origin = match self.band() {
                    Some(Band::Permission(_, _, origin, ..) | Band::Media(_, origin, ..)) => origin.clone(),
                    _ => return,
                };
                let tab = self.band().map_or(active, Band::tab);
                self.once.push((tab, origin.clone()));
                self.store.config.once.push(origin);
                self.answer_band(true);
            }
            "bande-oui" => self.answer_band(true),
            "bande-non" => self.answer_band(false),
            _ => {
                if let Some(name) = action.strip_prefix("page:").filter(|n| is_page(n)) {
                    self.page(name);
                } else if let Some(n) = NUMBERS.iter().position(|k| *k == action) {
                    // Ctrl+9 va au dernier onglet, comme dans Chrome.
                    let tab = if n == 8 { self.visible().next_back() } else { self.visible().nth(n) };
                    if let Some(id) = tab.map(|t| t.info.id) {
                        self.activate(id);
                    }
                }
            }
        }
    }

    fn message(&mut self, browser: i32, msg: Msg) {
        // Ces messages partent aussi pendant la fermeture : ils ne prouvent pas que l'utilisateur y a renoncé,
        // et la session serait réécrite avec les onglets déjà fermés en moins.
        if !matches!(msg.a.as_str(), "omni-sort" | "pret" | "quitter") {
            self.leaving = false;
            RELAUNCH.store(false, Relaxed);
        }
        let same = |b: &Option<Browser>| b.as_ref().is_some_and(|b| b.identifier() == browser);
        let sender = self.tabs.iter().chain(&self.docked).find(|t| same(&t.browser)).map(|t| t.info.id);
        let from = sender.unwrap_or(self.active);
        if self.tab_message(browser, &msg) || self.file_message(from, &msg) || self.home_message(from, &msg) {
            return;
        }
        match msg.a.as_str() {
            "pret" => match msg.v.as_str() {
                "haut" | "cote" | "pop" => {
                    let id = [TOP, SIDE, POP][["haut", "cote", "pop"].iter().position(|v| *v == msg.v).unwrap_or(0)];
                    if let Some(ui) = self.ui(id) {
                        ui.ready = true;
                        ui.sent.clear();
                    }
                    if id == TOP {
                        self.show_url(true);
                        if self.live.playing {
                            self.play(false); // barre rechargée par un changement de langue
                        }
                        if self.current().is_some_and(|t| t.info.shown_url().is_empty()) {
                            self.top.focus("url");
                        }
                    }
                }
                page => {
                    match page {
                        "history" => self.history = (String::new(), view::HISTORY_STEP),
                        "newtab" if self.store.config.wall_every == "onglet" => self.next_wall(),
                        "passwords" => _ = self.open_vault(),
                        "downloads" => self.seen(),
                        "tableau" => {
                            let weigh = || {
                                let dir = data_dir().join("Chromium/Default");
                                ["Cache", "Code Cache", "GPUCache"].iter().map(|name| diag::weigh(&dir.join(name))).sum()
                            };
                            background(weigh, |app, size| {
                                app.cache = Some(size);
                                app.render_pages("tableau");
                            });
                        }
                        "settings" | "welcome" => {
                            std::thread::spawn(|| emit(Ev::PrismSeen(prism::find().is_some())));
                        }
                        _ => {}
                    }
                    self.render_tab(from);
                    if page == "settings"
                        && let Some(script) = self.goal.take()
                    {
                        self.patch_script(from, &script);
                    }
                    self.ask_weather();
                    self.pulse();
                    if page == "newtab" && std::mem::take(&mut self.edit) {
                        self.patch_script(from, "F.edition(true)");
                    }
                }
            },
            "systeme" => {
                self.dark = msg.v == "true";
                if self.store.config.auto_theme {
                    self.follow_system();
                }
            }
            "onglet" => self.activate(msg.id),
            "fermer" => self.close(msg.id),
            "ouvrir" => self.go(self.active, &msg.v),
            "ouvrir-ici" => self.go(from, &msg.v),
            "ouvrir-fond" => self.open(&msg.v, false, true, Some(self.active)),
            "aller" => {
                let url = nav::resolve(&self.store.config, &msg.v);
                if !msg.v.trim().is_empty() && msg.k != "echap" {
                    self.go(from, &url);
                }
            }
            "ouvrir-onglet" => self.open(&msg.v, false, false, Some(from)),
            "edition" => match self.tabs.iter().find(|t| t.page() == Some("newtab") && !t.info.private).map(|t| t.info.id) {
                Some(id) => {
                    self.activate(id);
                    self.patch_script(id, "F.edition(true)");
                }
                None => {
                    self.edit = true;
                    self.open(NEWTAB, false, false, Some(from));
                }
            },
            "bienvenue-fin" => {
                self.store.config.welcomed = true;
                self.save_soon();
                self.go(from, NEWTAB);
            }
            "sans-chiffrement" => {
                if let Some(url) = self.tab(from).and_then(|t| t.plain.take()) {
                    shield::allow_plain(&url);
                    self.go(from, &url);
                }
            }
            "site-oubli" => {
                self.forget_site(&msg.v);
                self.close_popup();
            }
            "profil" => {
                self.close_popup();
                self.profile_done(profiles::open(msg.id));
            }
            "profil-gerer" => {
                self.close_popup();
                self.open_settings("profils", "");
            }
            "profil-nom" => {
                let done = profiles::rename(base_dir(), msg.id, &msg.v);
                self.profile_done(done);
            }
            "profil-moins" => {
                let id = msg.id;
                self.profile_said = "Suppression…".into();
                background(move || profiles::remove(base_dir(), id), App::profile_done);
            }
            "profil-plus" | "profil-double" => {
                let from = (msg.a == "profil-double").then_some(msg.id);
                self.profile_said = "Création…".into();
                if let Err(error) = self.store.save().map_err(|e| e.to_string()).and_then(|()| self.store.flush()) {
                    return self.profile_done(Err(error)); // copier un état périmé serait pire que ne rien copier
                }
                let make = move || profiles::create(base_dir(), if from.is_some() { "Copie" } else { "Nouveau profil" }, from);
                background(make, |app, made| app.profile_done(made.and_then(profiles::open)));
            }
            "panneau" => {
                self.close_popup();
                self.show_panel(&msg.v);
            }
            "lecteur-jouer" | "lecteur-image" => {
                let action = if msg.a == "lecteur-jouer" { "jouer" } else { "image" };
                self.ask_player(msg.id, action);
            }
            "lecteur-voir" => self.activate(msg.id),
            "extensions-gerer" => {
                self.close_popup();
                self.open_settings("extensions", "");
            }
            "panneau-plus" => {
                self.close_popup();
                let Some(info) = self.current().map(|t| t.info.clone()).filter(|i| i.url.starts_with("http")) else { return };
                let panels = &mut self.store.config.panels;
                if panels.len() < 12 && !panels.iter().any(|p| p.url == info.url) {
                    panels.push(Link { url: info.url.clone(), title: info.label().into(), ..Link::default() });
                }
                self.save_soon();
                self.show_panel(&info.url);
            }
            "panneau-fermer" | "panneau-moins" | "panneau-onglet" => {
                self.close_popup();
                let id = self.panel;
                let Some((url, origin)) = self.tab(id).map(|t| (t.info.url.clone(), t.origin.clone())) else { return };
                if msg.a == "panneau-moins" {
                    self.store.config.panels.retain(|p| p.url != origin);
                    self.save_soon();
                }
                self.close(id);
                if msg.a == "panneau-onglet" {
                    self.open(&url, false, false, Some(self.active));
                }
            }
            "note-page" => {
                let Some(info) = self.current().map(|t| t.info.clone()).filter(|i| i.url.starts_with("http")) else { return };
                let notes = &mut self.store.focus.notes;
                let gap = if notes.is_empty() || notes.ends_with('\n') { "" } else { "\n" };
                let line = format!("{gap}{}\n{}\n", info.label(), info.url);
                if notes.chars().count() + line.chars().count() > 20_000 {
                    return self.say("alert", "Le bloc-notes est plein : 20 000 caractères.", None);
                }
                *notes += &line;
                self.share_notes(false);
                self.save_soon();
            }
            "sessions-plus" => {
                self.close_popup();
                let tabs: Vec<SavedTab> = self.saved_tabs().into_iter().filter(|t| t.space == self.space && t.url.starts_with("http")).collect();
                if tabs.is_empty() {
                    return self.say("couches", "Aucune page à enregistrer dans cet espace.", None);
                }
                let groups = self.groups.iter().filter(|g| tabs.iter().any(|t| t.group == g.id)).cloned().collect();
                let name = view::space_names(&self.spaces).find(|s| s.0 == self.space).map_or("Session", |s| s.1).to_owned();
                self.say("couches", &format!("{} onglets enregistrés dans l’historique.", tabs.len()), None);
                let kept = &mut self.store.session.kept;
                let id = kept.iter().map(|k| k.id + 1).max().unwrap_or(1);
                kept.push(Kept { id, name, when: now(), tabs, groups });
                self.save_soon();
                self.render_pages("history");
            }
            "sessions-nom" => {
                if let Some(kept) = self.store.session.kept.iter_mut().find(|k| k.id == msg.id) {
                    kept.name = msg.v.trim().chars().take(40).collect();
                    self.save_soon();
                }
            }
            "sessions-moins" => {
                self.store.session.kept.retain(|k| k.id != msg.id);
                self.save_soon();
                self.render_pages("history");
            }
            "sessions-ouvrir" => self.open_kept(msg.id),
            "liste-lire" => self.fetch_list(true),
            "liste-moins" => {
                _ = std::fs::remove_file(data_dir().join(shield::LIST));
                shield::load_list(data_dir());
                self.store.config.list_url.clear();
                self.list_said.clear();
                self.save_soon();
                self.render_settings();
            }
            "regle-moins" => {
                self.store.config.rules.remove(&msg.v);
                self.restyle();
                self.render_settings();
            }
            "site-regle" | "site-dossier" | "site-effacer" => {
                let Some(url) = self.current().map(|t| t.info.url.clone()) else { return };
                let site = shield::site(&url).to_owned();
                if msg.a == "site-effacer" {
                    self.close_popup();
                    return self.clear_site(&url);
                }
                let rule = self.store.config.rules.entry(site.clone()).or_default();
                match msg.v.as_str() {
                    "libre" => rule.free = !rule.free,
                    "muet" => rule.mute = !rule.mute,
                    "eveil" => rule.awake = !rule.awake,
                    _ if !rule.folder.is_empty() => rule.folder.clear(),
                    _ => {
                        self.close_popup();
                        self.rule_site = site;
                        return self.pick("site", FileDialogMode::OPEN_FOLDER, "Dossier pour ce site", "");
                    }
                }
                let (mute, free) = (rule.mute, msg.v == "libre");
                self.store.config.rules.retain(|_, rule| *rule != shield::Rule::default());
                if let Some(host) = self.host().filter(|_| msg.v == "muet") {
                    host.set_audio_muted(mute.into());
                }
                if let Some(tab) = self.current().filter(|_| msg.v == "muet") {
                    tab.info.muted = mute;
                }
                self.close_popup();
                self.restyle(); // le filtre lit une copie des réglages
                self.render_settings();
                if free {
                    self.act("recharger");
                }
            }
            "remettre" => {
                self.remember();
                self.store.config.reset(&msg.v);
                self.apply_prefs();
                self.restyle();
                self.render_settings();
            }
            "outil-plus" | "outil-moins" | "outils-ordre" => {
                let bar = &mut self.store.config.toolbar;
                match msg.a.as_str() {
                    "outil-plus" => bar.push(msg.v),
                    "outil-moins" => bar.retain(|id| *id != msg.v),
                    _ => *bar = msg.v.split(' ').map(String::from).collect(),
                }
                modules::clean_toolbar(bar);
                self.restyle();
                self.render_settings();
            }
            "moteur" => {
                self.store.config.engine = msg.v;
                self.restyle();
                self.render_settings();
            }
            "moteur-modifier" => {
                self.editing = msg.v;
                self.render_settings();
            }
            "moteur-moins" => {
                self.store.config.engines.retain(|e| e.id != msg.v);
                self.restyle();
                self.render_settings();
            }
            "moteurs-origine" => {
                let engines = &mut self.store.config.engines;
                let mut list = nav::builtin_engines();
                engines.retain(|e| !list.iter().any(|b| b.id == e.id));
                list.append(engines);
                *engines = list;
                self.restyle();
                self.render_settings();
            }
            "moteur-garder" => match self.keep_engine(&msg.v) {
                Ok(()) => {
                    self.editing.clear();
                    self.restyle();
                    self.render_settings();
                }
                Err(error) => self.update_settings(&[("retour-moteur", error.into())]),
            },
            "reessayer" => {
                if let Some(url) = self.tab(from).and_then(|t| t.error.as_ref()).map(|e| e.0.clone()) {
                    self.go(from, &url);
                }
            }
            "omni" | "chercher" => {
                let private = self.current().is_none_or(|t| t.info.private);
                let open: Vec<TabInfo> =
                    self.tabs.iter().filter(|t| t.info.id != self.active).map(|t| t.info.clone()).collect();
                let spaces: Vec<(u32, String)> =
                    view::space_names(&self.spaces).map(|(id, name)| (id, name.to_owned())).collect();
                self.omni = Omni {
                    items: nav::suggest(&self.store, &msg.v, &open, &spaces),
                    _request: nav::suggest_url(&self.store.config, &msg.v).filter(|_| !private).and_then(|url| {
                        let typed = msg.v.clone();
                        net::get(&url, move |body| emit(Ev::Suggested(typed, nav::parse_suggest(&body))))
                    }),
                    typed: msg.v,
                    page: (msg.a == "chercher").then_some(from),
                    place: (msg.x, msg.y + 5, msg.w),
                    selected: None,
                };
                self.show_suggestions();
            }
            "omni-touche" => self.omni_key(&msg.k, &msg.v),
            "omni-sort" => {
                if self.popup == Popup::Suggestions {
                    // Un clic sur la liste retire d'abord le clavier à la barre : garder de quoi y répondre.
                    let items = std::mem::take(&mut self.omni.items);
                    self.close_popup();
                    self.omni.items = items;
                }
            }
            "suggestion" => {
                let item = msg.v.parse().ok().and_then(|n: usize| self.omni.items.get(n)).cloned();
                self.close_popup();
                match item {
                    Some(item) if !item.act.is_empty() => self.command(&item.act),
                    Some(item) => self.go(from, &item.url),
                    None => {}
                }
            }
            "trouver" => {
                for band in &mut self.bands {
                    if let Band::Find(text) = band {
                        text.clone_from(&msg.v);
                    }
                }
                self.find(true, false);
            }
            "trouver-touche" => match msg.k.as_str() {
                "echap" => self.answer_band(false),
                "maj-entree" => self.find(false, true),
                _ => self.find(true, true),
            },
            "auth-nom" | "auth-mdp" => {
                let active = self.active;
                for band in self.bands.iter_mut().filter(|b| b.tab() == active) {
                    if let Band::Auth(_, _, user, password, _) = band {
                        if msg.a == "auth-nom" { user } else { password }.clone_from(&msg.v);
                    }
                }
            }
            "auth-touche" => self.answer_band(msg.k != "echap"),
            "hist-cherche" => {
                self.history = (msg.v, view::HISTORY_STEP);
                self.show_history();
            }
            "hist-plus" => {
                self.history.1 += view::HISTORY_STEP;
                self.show_history();
            }
            "hist-suppr" => {
                self.store.history.remove(&msg.v);
                self.show_history();
                self.save_soon();
            }
            "hist-vider" => self.patch_tab(
                from,
                "vider",
                r#"<button class="btn fort" data-a="hist-vider-oui">Confirmer : tout effacer et se déconnecter des sites</button>"#,
            ),
            "hist-vider-oui" => {
                self.store.history.clear();
                self.store.session.closed.clear();
                self.store.time.clear();
                self.store.shield.clear();
                if let Some(cookies) = cookie_manager_get_global_manager(None) {
                    cookies.delete_cookies(None, None, None);
                }
                if let Some(context) = request_context_get_global_context() {
                    // Sans fonction de retour, Chromium en appelle une nulle à la fin et s'arrête net.
                    context.clear_http_cache(Some(&mut Cleared::new()));
                }
                self.history = (String::new(), view::HISTORY_STEP);
                self.render_pages("history");
                self.save_soon();
            }
            "moteur-verifier" => {
                self.engine_said = "Vérification…".into();
                self.engine_query = net::get(engine::LATEST, |answer| {
                    emit(Ev::Done(Box::new(move |app| {
                        app.engine_said = engine::compare(&answer);
                        app.engine_query = None;
                        app.render_settings();
                    })));
                });
                self.render_settings();
            }
            "endormir" => {
                self.sleep(msg.id);
                self.refresh();
                self.measure();
            }
            "fuseau" => {
                self.clock.0 = msg.v.parse().ok();
                self.live.day = self.today();
                self.turn_home();
                self.turn_wall();
            }
            "rouvrir-lot" => {
                self.close_popup();
                for _ in 0..msg.id {
                    self.act("rouvrir");
                }
            }
            "ferme-rouvrir" => self.reopen(msg.id as usize),
            "fav-suppr" => {
                self.store.bookmarks.retain(|b| b.url != msg.v);
                self.render_pages("bookmarks");
                self.save_soon();
            }
            "theme" => {
                self.store.config.theme = msg.v;
                self.theme_picked();
                self.theme_changed();
            }
            "module" => {
                modules::apply(&mut self.store.config, &msg.v);
                self.theme_picked();
                self.restyle();
                self.render_settings();
            }
            "accent" => {
                if self.set_color("accent", &msg.v) {
                    self.theme_changed();
                }
            }
            "theme-nom" => {
                if !msg.v.trim().is_empty() {
                    self.store.config.editable_theme().name = msg.v;
                    self.update_settings(&[("themes", settings::theme_grid(&self.store.config))]);
                    self.save_soon();
                }
            }
            "theme-suppr" => {
                let config = &mut self.store.config;
                config.custom_themes.retain(|t| t.id != config.theme);
                config.theme = Theme::builtin()[0].id.clone();
                self.theme_changed();
            }
            "theme-import" => {
                let known = modules::receive(&mut self.store.config, &msg.v);
                if known {
                    self.theme_picked();
                    self.restyle();
                    self.render_settings();
                }
                let answer = if known {
                    "Apparence importée."
                } else {
                    "Texte non reconnu : il faut un nom et cinq couleurs au format #rrggbb."
                };
                self.update_settings(&[("retour", answer.into())]);
            }
            "raccourci-plus" => {
                let (url, name) = msg.v.split_once('\n').unwrap_or((&msg.v, ""));
                let Some(url) = nav::as_url(url).filter(|u| u.starts_with("http://") || u.starts_with("https://")) else {
                    return;
                };
                let title = if name.trim().is_empty() { nav::host(&url) } else { name.trim() }.to_owned();
                let shortcuts = &mut self.store.config.shortcuts;
                shortcuts.retain(|s| s.url != url);
                shortcuts.push(Link { url, title, ..Link::default() });
                self.restyle();
            }
            "raccourci-moins" => {
                self.store.config.shortcuts.retain(|s| s.url != msg.v);
                self.restyle();
            }
            other => {
                if let Some(key) = other.strip_prefix("couleur:") {
                    // Pas « editeur » : remplacer le champ fermerait le sélecteur de couleur ouvert.
                    if self.set_color(key, &msg.v) {
                        self.restyle();
                        self.update_settings(&[
                            ("themes", settings::theme_grid(&self.store.config)),
                            ("perso", settings::theme_owner(&self.store.config)),
                        ]);
                    }
                } else if let Some(key) = other.strip_prefix("regler:") {
                    self.set(key, &msg.v);
                } else if let Some(name) = other.strip_prefix("ici:").filter(|n| is_page(n)) {
                    self.go(from, &format!("ferrox://{name}/"));
                } else {
                    if self.popup == Popup::Menu {
                        // Le menu disparaît : sans cela, le clavier resterait dans une vue cachée.
                        self.focus_page_view();
                    }
                    self.close_popup();
                    self.act(other);
                }
            }
        }
    }

    fn patch_tab(&self, id: u32, region: &str, html: &str) {
        if let Some(tab) = self.tabs.iter().find(|t| t.info.id == id) {
            run_in_tab(tab, &format!("F.patch({})", json(&HashMap::from([(region, html)]))));
        }
    }

    fn omni_key(&mut self, key: &str, value: &str) {
        match key {
            "bas" | "haut" if self.popup == Popup::Suggestions => {
                let count = self.omni.items.len();
                // Un cran de plus que la liste : revenir au texte saisi.
                let slot = self.omni.selected.map_or(0, |n| n + 1);
                let slot = (slot + if key == "bas" { 1 } else { count }) % (count + 1);
                self.omni.selected = slot.checked_sub(1);
                let shown = match self.omni.selected.map(|n| &self.omni.items[n]) {
                    Some(item) if item.kind == "web" => item.title.clone(),
                    Some(item) if item.kind != "search" && item.act.is_empty() => item.url.clone(),
                    _ => self.omni.typed.clone(),
                };
                run(self.top.browser.as_ref(), &format!("F.url({},true)", json(&shown)));
            }
            "entree" | "alt-entree" | "maj-entree" => {
                let command = value.trim_start().starts_with(['>', '@']);
                let picked = self.omni.selected.or(command.then_some(0));
                let chosen = picked.and_then(|n| self.omni.items.get(n)).cloned();
                self.close_popup();
                match &chosen {
                    Some(item) if !item.act.is_empty() => return self.command(&item.act),
                    None if command => return self.show_url(true),
                    _ => {}
                }
                let url = chosen.map_or_else(|| nav::resolve(&self.store.config, value), |s| s.url);
                if value.trim().is_empty() {
                } else if key == "alt-entree" {
                    let private = self.current().is_some_and(|t| t.info.private);
                    self.open(&url, private, false, Some(self.active));
                } else {
                    self.go(self.active, &url);
                }
            }
            "echap" => {
                self.close_popup();
                self.show_url(true);
                self.focus_page_view();
            }
            _ => {}
        }
    }

    /// Commande choisie dans la liste : `action` ou `action=valeur`. La barre reprend l'adresse de la page.
    fn command(&mut self, action: &str) {
        self.show_url(true);
        self.focus_page_view();
        let Some((what, value)) = action.split_once('=') else {
            // « moteur-verifier » et ses pareilles sont des messages, pas des raccourcis.
            if action == "moteur-verifier" {
                self.open_settings("apropos", "");
                return self.message(-1, Msg { a: action.into(), ..Msg::default() });
            }
            return self.act(action);
        };
        let number = value.parse().unwrap_or(0);
        match what {
            "onglet" => self.activate(number),
            "ferme" => self.reopen(number as usize),
            "espace" => self.go_to_space(number),
            "rubrique" => self.open_settings(value, ""),
            "reglage" => self.open_settings("", value),
            _ => self.message(-1, Msg { a: what.into(), v: value.into(), id: number, ..Msg::default() }),
        }
    }

    /// Ouvre les réglages sur une rubrique, ou sur une recherche.
    fn open_settings(&mut self, section: &str, search: &str) {
        let script = format!("F.section({},{})", json(&section), json(&search));
        self.page("settings");
        if let Some(tab) = self.current() {
            run_in_tab(tab, &format!("window.{script}"));
        }
        self.goal = Some(script); // si la page se charge encore, elle le lira une fois prête
    }

    /// Ferme des onglets d'un coup, et propose de revenir en arrière.
    fn close_many(&mut self, ids: &[u32], what: &str) {
        ids.iter().for_each(|id| self.close(*id));
        match ids.len() {
            0 => self.say("tab", &format!("Aucun onglet {what}."), None),
            n => {
                let extra = format!(r#"data-id="{n}""#);
                self.say("tab", &format!("{n} onglets fermés."), Some(("rouvrir-lot", &extra, "Annuler")));
            }
        }
    }

    /// Onglets que personne n'a regardés depuis un jour. Un onglet que la veille épargne fait quelque chose.
    fn unused(&self) -> Vec<u32> {
        let limit = now().saturating_sub(86_400);
        let sleeps = self.store.config.sleep_minutes > 0;
        self.tabs
            .iter()
            .filter(|t| t.info.id != self.active && !t.info.pinned && !t.capture && t.seen < limit)
            .filter(|t| t.info.asleep || !sleeps)
            .map(|t| t.info.id)
            .collect()
    }

    /// Onglets qui montrent la même page qu'un autre ; le plus récemment vu reste.
    fn doubles(&self) -> Vec<u32> {
        let mut order: Vec<&Tab> = self.tabs.iter().filter(|t| !t.info.private).collect();
        order.sort_by_key(|t| (t.info.id != self.active, !t.info.pinned, std::cmp::Reverse(t.used)));
        let mut known = HashSet::new();
        let twice = order.into_iter().filter(|t| !known.insert(t.info.url.as_str()));
        twice.filter(|t| t.info.id != self.active && !t.info.pinned).map(|t| t.info.id).collect()
    }

    fn patch_script(&self, id: u32, script: &str) {
        if let Some(tab) = self.tabs.iter().find(|t| t.info.id == id) {
            run_in_tab(tab, script);
        }
    }

    /// Le thème choisi devient celui de son mode ; s'il contredit le système, le mode automatique s'arrête.
    fn theme_picked(&mut self) {
        let config = &mut self.store.config;
        let dark = config.current_theme().is_dark();
        *if dark { &mut config.theme_dark } else { &mut config.theme_light } = config.theme.clone();
        config.auto_theme &= dark == self.dark;
    }

    fn follow_system(&mut self) {
        let config = &mut self.store.config;
        config.theme = if self.dark { &config.theme_dark } else { &config.theme_light }.clone();
        self.restyle();
        self.render_settings();
    }

    /// Cherche un lecteur dans chaque onglet éveillé, panneau compris.
    fn find_players(&mut self) {
        self.players.clear();
        let web = |t: &&Tab| t.browser.is_some() && t.info.url.starts_with("http");
        let ids: Vec<u32> = self.tabs.iter().chain(&self.docked).filter(web).map(|t| t.info.id).collect();
        ids.into_iter().for_each(|id| self.ask_player(id, ""));
    }

    fn ask_player(&mut self, id: u32, action: &str) {
        let script = include_str!("../assets/lecture.js").replace("(ACTION)", &format!("({})", json(&action)));
        let Some(tab) = self.tab(id) else { return };
        tab.evaluate(&script, move |app, value| {
            app.players.retain(|p| p.id != id);
            if let Ok(player) = serde_json::from_value::<Player>(value) {
                app.players.push(Player { id, ..player });
                app.players.sort_by_key(|p| (!p.playing, p.id));
            }
            if app.shown == Shown::Media && app.popup == Popup::Menu {
                app.show_menu();
            }
        });
    }

    /// Image de l'onglet, gardée en mémoire et ouverte dans la page de retouche. `whole` : toute la hauteur.
    fn capture_page(&mut self, whole: bool) {
        let private = self.current().is_some_and(|t| t.info.private);
        let take = move |app: &mut App, clip: Option<serde_json::Value>| {
            let mut params = serde_json::json!({ "format": "png", "captureBeyondViewport": clip.is_some() });
            if let Some(clip) = clip {
                params["clip"] = clip;
            }
            let Some(tab) = app.current() else { return };
            tab.ask("Page.captureScreenshot", params, move |app, value| {
                match value["data"].as_str().and_then(crate::ext::base64) {
                    Some(image) => {
                        *crate::scheme::CAPTURE.lock().expect("capture") = image;
                        app.open("ferrox://capture/", private, false, Some(app.active));
                    }
                    None => app.say("alert", "Cette page n’a pas pu être capturée.", None),
                }
            });
        };
        if !whole {
            return take(self, None);
        }
        let Some(tab) = self.current() else { return };
        tab.ask("Page.getLayoutMetrics", serde_json::json!({}), move |app, value| {
            let size = &value["cssContentSize"];
            let (width, height) = (size["width"].as_f64().unwrap_or(0.0), size["height"].as_f64().unwrap_or(0.0));
            if width < 1.0 || height < 1.0 {
                return app.say("alert", "Cette page n’a pas pu être capturée.", None);
            }
            // Chromium ne sait pas dessiner une image plus haute.
            let clip =
                serde_json::json!({ "x": 0, "y": 0, "width": width, "height": height.min(16_000.0), "scale": 1 });
            take(app, Some(clip));
        });
    }

    /// Rouvre une session enregistrée dans un espace neuf, onglets en veille : rien d'ouvert n'est touché.
    fn open_kept(&mut self, id: u32) {
        let Some(kept) = self.store.session.kept.iter().find(|k| k.id == id).cloned() else { return };
        let space = self.spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.spaces.push(Space { id: space, name: kept.name });
        let shift = self.groups.iter().map(|g| g.id).max().unwrap_or(0);
        self.groups.extend(kept.groups.into_iter().map(|g| Group { id: g.id + shift, ..g }));
        for saved in kept.tabs {
            let mut tab = Tab::new(NEXT_ID.fetch_add(1, Relaxed), &saved.url);
            tab.info.title = saved.title;
            let group = if saved.group == 0 { 0 } else { saved.group + shift };
            (tab.info.pinned, tab.info.group, tab.info.space) = (saved.pinned, group, space);
            self.tabs.push(tab);
        }
        self.arrange();
        self.go_to_space(space);
    }

    /// Recopie les notes partout où elles sont affichées, sauf, pendant la frappe, là où l'on écrit.
    fn share_notes(&self, typing: bool) {
        let notes = json(&self.store.focus.notes);
        let script = format!(
            r##"for (const n of document.querySelectorAll("#notes")) if (!{typing} || !document.hasFocus() || n !== document.activeElement) n.value = {notes}"##
        );
        for tab in self.tabs.iter().chain(&self.docked).filter(|t| matches!(t.page(), Some("newtab" | "notes"))) {
            run_in_tab(tab, &script);
        }
    }

    fn profile_done(&mut self, done: Result<(), String>) {
        self.profile_said = done.err().unwrap_or_default();
        self.render_settings();
    }

    /// Range les blocages signalés par le fil réseau : par onglet, et dans le journal s'il n'est pas privé.
    fn tally(&mut self) {
        let pending = std::mem::take(&mut *shield::PENDING.lock().expect("blocages"));
        for (id, counts) in pending {
            if self.tab(id).is_some_and(|t| !t.info.private) {
                self.store.stopped(self.today(), &counts);
            }
            let page = self.blocked.entry(id).or_default();
            for (domain, count) in counts {
                *page.entry(domain).or_default() += count;
            }
        }
    }

    /// L'onglet a quitté le site autorisé pour cette fois : Chromium doit redemander.
    fn end_once(&mut self, tab: u32, url: &str) {
        let left = |(t, origin): &(u32, String)| *t == tab && nav::host(origin) != nav::host(url);
        let gone: Vec<String> = self.once.iter().filter(|o| left(o)).map(|o| o.1.clone()).collect();
        self.once.retain(|o| !left(o));
        for origin in gone {
            if !self.once.iter().any(|o| o.1 == origin) {
                self.store.config.once.retain(|o| *o != origin);
                self.unset_site(&origin);
            }
        }
    }

    /// Relit la liste de blocage choisie, une fois par semaine ou à la demande.
    fn fetch_list(&mut self, asked: bool) {
        let config = &self.store.config;
        let url = config.list_url.trim().to_owned();
        if self.list_query.is_some() || url.is_empty() || !asked && now() < config.list_when + 7 * 86_400 {
            return;
        }
        if !url.starts_with("https://") {
            self.list_said =
                "Seule une adresse https est acceptée : une liste modifiée en chemin bloquerait n’importe quoi.".into();
            return self.render_settings();
        }
        self.store.config.list_when = now();
        self.list_said = "Lecture de la liste…".into();
        self.list_query = net::get_up_to(&url, shield::MAX_LIST, |body| {
            // Lecture et écriture ici, sur le fil de la requête : une grande liste ne doit pas figer la fenêtre.
            let count = shield::parse_list(&String::from_utf8_lossy(&body)).len();
            let kept = count > 0 && crate::store::write_bytes(&data_dir().join(shield::LIST), &body).is_ok();
            if kept {
                shield::load_list(data_dir());
            }
            emit(Ev::Done(Box::new(move |app| {
                app.list_query = None;
                app.list_said = if kept {
                    format!("{count} domaines bloqués en plus.")
                } else {
                    "Aucun domaine trouvé à cette adresse. La liste précédente reste en place.".into()
                };
                app.render_settings();
            })));
        });
        self.render_settings();
    }

    fn forget_site(&mut self, site: &str) {
        self.store.config.sites.remove(site);
        self.unset_site(site);
        self.save_soon();
        self.render_settings();
    }

    fn unset_site(&self, site: &str) {
        use ContentSettingTypes as T;
        // Chromium garde aussi la réponse de son côté.
        if let Some(context) = request_context_get_global_context() {
            for kind in
                [T::GEOLOCATION, T::NOTIFICATIONS, T::MEDIASTREAM_MIC, T::MEDIASTREAM_CAMERA, T::CLIPBOARD_READ_WRITE]
            {
                let url = site.into();
                context.set_content_setting(Some(&url), Some(&url), kind, ContentSettingValues::DEFAULT);
            }
        }
    }

    fn keep_engine(&mut self, text: &str) -> Result<(), &'static str> {
        let fields: Vec<&str> = text.split('\n').map(str::trim).collect();
        let [id, name, key, url] = fields[..] else { return Err("Formulaire incomplet.") };
        let config = &mut self.store.config;
        if name.is_empty() {
            return Err("Il manque le nom.");
        }
        if !nav::valid_engine(url) {
            return Err("L’adresse doit commencer par https:// et contenir %s à la place de la recherche.");
        }
        let key = key.to_lowercase();
        if key.contains(char::is_whitespace) || key.starts_with('>') {
            return Err("Le mot-clé s’écrit sans espace.");
        }
        if !key.is_empty() && config.engines.iter().any(|e| e.key == key && e.id != id) {
            return Err("Ce mot-clé sert déjà à un autre moteur.");
        }
        let engine = |id: String| Engine { id, name: name.into(), key: key.clone(), url: url.into() };
        match config.engines.iter_mut().find(|e| e.id == id) {
            Some(old) => *old = engine(id.into()),
            None => {
                let ids: Vec<String> =
                    config.engines.iter().filter_map(|e| e.id.strip_prefix("perso-").map(Into::into)).collect();
                let id = format!("perso-{}", crate::store::free_id(ids.iter().map(String::as_str)));
                config.engines.push(engine(id));
            }
        }
        Ok(())
    }

    fn relaunch(&mut self) {
        RELAUNCH.store(true, Relaxed);
        self.quit();
    }

    fn set_color(&mut self, key: &str, value: &str) -> bool {
        if rgb(value).is_none() {
            return false;
        }
        let theme = self.store.config.editable_theme();
        let Some((_, _, color)) = theme.colors_mut().into_iter().find(|c| c.0 == key) else { return false };
        *color = value.into();
        true
    }

    fn theme_changed(&mut self) {
        self.restyle();
        let shared = view::esc(&modules::share(&self.store.config));
        self.update_settings(&[
            ("themes", settings::theme_grid(&self.store.config)),
            ("editeur", settings::theme_editor(&self.store.config)),
            ("perso", settings::theme_owner(&self.store.config)),
            ("partage", shared),
        ]);
    }

    fn set(&mut self, key: &str, value: &str) {
        let config = &mut self.store.config;
        let on = value == "true";
        let number = |max: u32| value.parse().unwrap_or(0).min(max);
        match key {
            "panel_width" => config.panel_width = value.parse().unwrap_or(400).clamp(300, 700),
            "side_tabs" => config.side_tabs = on,
            "bookmarks_bar" => config.bookmarks_bar = on,
            "native_frame" => config.native_frame = on,
            "web_suggest" => config.web_suggest = on,
            "wallpaper" => config.wallpaper = on,
            "wall_motion" => config.wall_motion = on,
            "animations" => config.animations = on,
            "restore" => config.restore = on,
            "ask_download" => config.ask_download = on,
            "prism" => config.prism = on,
            "focus_block" => config.focus_block = on,
            "block_trackers" => config.block_trackers = on,
            "block_cookies" => config.block_cookies = on,
            "do_not_track" => config.do_not_track = on,
            "https_only" => config.https_only = on,
            "tab_style" => config.tab_style = value.into(),
            "font" => config.font = value.into(),
            "css" => config.css = value.into(),
            "engine" => config.engine = value.into(),
            "home" => config.home = value.trim().into(),
            "language" => config.language = value.into(),
            "languages" => config.languages = value.trim().into(),
            "focus_sites" => config.focus_sites = value.chars().take(10_000).collect(),
            "wall_every" => config.wall_every = value.into(),
            "wipe_history" => config.wipe_history = on,
            "wipe_data" => config.wipe_data = on,
            "sort_downloads" => config.sort_downloads = on,
            "list_url" => config.list_url = value.trim().chars().take(500).collect(),
            "wall_from" => config.wall_from = value.into(),
            "wall_random" => config.wall_random = on,
            "wall_shrink" => config.wall_shrink = on,
            "wall_moment0" | "wall_moment1" | "wall_moment2" | "wall_moment3" => {
                config.wall_moments[usize::from(key.as_bytes()[11] - b'0')] = value.into();
            }
            "density" => config.density = number(2),
            "radius" => config.radius = number(20),
            "border" => config.border = number(4),
            "glass_blur" => config.glass_blur = number(40),
            "glass_opacity" => config.glass_opacity = number(100),
            "font_size" => config.font_size = number(18).max(11),
            "wallpaper_dim" => config.wallpaper_dim = number(90),
            "wall_blur" => config.wall_blur = number(60),
            "wall_color" => config.wall_color = number(200),
            "wall_light" => config.wall_light = number(170).max(30),
            "sleep_minutes" => config.sleep_minutes = number(1440),
            "theme_light" | "theme_dark" => {
                let dark = key == "theme_dark";
                *if dark { &mut config.theme_dark } else { &mut config.theme_light } = value.into();
                if config.current_theme().is_dark() != dark {
                    return self.save_soon();
                }
                config.theme = value.into();
                return self.theme_changed();
            }
            "mode" => {
                config.auto_theme = value == "auto";
                config.theme = match value {
                    "clair" => config.theme_light.clone(),
                    "sombre" => config.theme_dark.clone(),
                    _ if self.dark => config.theme_dark.clone(),
                    _ => config.theme_light.clone(),
                };
                return self.theme_changed();
            }
            _ => return,
        }
        self.restyle();
        match key {
            "block_cookies" | "do_not_track" => self.apply_prefs(),
            "focus_block" | "focus_sites" => self.follow_focus(),
            "language" => self.change_language(),
            _ => {}
        }
    }

    /// Les textes français d'origine ne sont plus dans les pages : elles se rechargent.
    fn change_language(&mut self) {
        crate::langue::set(&self.store.config.language);
        run(self.top.browser.as_ref(), "location.reload()");
        run(self.side.browser.as_ref(), "location.reload()");
        run(self.pop.browser.as_ref(), "location.reload()");
        for tab in self.tabs.iter().chain(&self.docked).filter(|t| t.page().is_some_and(is_page)) {
            run_in_tab(tab, "location.reload()");
        }
    }

    // ------------------------------------------------------------ sauvegarde

    fn save_soon(&mut self) {
        if !self.saving {
            self.saving = true;
            later(Ev::Save, 2_000);
        }
    }

    fn save(&mut self) {
        if self.leaving || self.frozen {
            return; // la session a été figée avant la fermeture des onglets
        }
        let kept = self.tabs.iter().filter(|t| t.kept());
        let session = &mut self.store.session;
        session.active = kept.into_iter().position(|t| t.info.id == self.active).unwrap_or(0);
        (session.groups, session.spaces, session.space) = (self.groups.clone(), self.spaces.clone(), self.space);
        self.store.session.tabs = self.saved_tabs();
        if let Err(error) = self.store.save() {
            eprintln!("Sauvegarde impossible dans {} : {error}", data_dir().display());
        }
    }
}

impl Band {
    /// Onglet concerné (0 : quel que soit l'onglet).
    fn tab(&self) -> u32 {
        match self {
            Band::Find(_) | Band::Phase(..) | Band::Engine(_) => 0,
            Band::Permission(tab, ..) | Band::Media(tab, ..) | Band::Auth(tab, ..) => *tab,
        }
    }
}

fn interface(id: u32, name: &str) -> Option<BrowserView> {
    // Seule l'interface peut écrire dans le presse-papiers par script (« Copier l'adresse du lien »).
    let settings = BrowserSettings { javascript_access_clipboard: State::ENABLED, ..Default::default() };
    browser_view_create(
        Some(&mut TabClient::new(id)),
        Some(&format!("ferrox://{name}/").as_str().into()),
        Some(&settings),
        None,
        None,
        Some(&mut TabView::new(id)),
    )
}

type Answered = Box<dyn FnOnce(&mut App, serde_json::Value) + Send>;

// Réponse à une seule commande DevTools. `call` : son numéro, connu après l'envoi mais avant la réponse.
wrap_dev_tools_message_observer! {
    struct Probe { call: Arc<AtomicI32>, done: Arc<Mutex<Option<Answered>>> }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            message_id: i32,
            success: i32,
            result: Option<&[u8]>,
        ) {
            if message_id != self.call.load(Relaxed) {
                return;
            }
            let Some(done) = self.done.lock().expect("réponse").take() else { return };
            // Une capture de page entière pèse des mégaoctets : jamais sur ce fil.
            let result = result.filter(|_| success != 0).map(<[u8]>::to_vec).unwrap_or_default();
            thread::spawn(move || {
                let value = serde_json::from_slice(&result).unwrap_or_default();
                emit(Ev::Done(Box::new(move |app| done(app, value))));
            });
        }
    }
}

fn open_path(path: &Path, reveal: bool) {
    let mut command;
    if cfg!(target_os = "macos") {
        command = Command::new("open");
        if reveal {
            command.arg("-R");
        }
        command.arg(path);
    } else if cfg!(target_os = "windows") {
        command = Command::new("explorer");
        if reveal {
            command.arg("/select,");
        }
        command.arg(path);
    } else {
        command = Command::new("xdg-open");
        command.arg(if reveal { path.parent().unwrap_or(path) } else { path });
    }
    if let Err(error) = command.spawn() {
        eprintln!("Ouverture impossible : {error}");
    }
}
