//! État de l'application et boucle d'événements (fil d'interface de CEF).

use crate::{
    handlers::{FULLSCREEN, MENU, MainWindow, NEXT_ID, NUMBERS, QUITTING, TabClient, TabView, is_page},
    import, modules,
    nav::{self, Suggestion},
    scheme::{self, CONFIG, Factory, Msg, SCHEME, text},
    store::{Link, Store, Theme, data_dir, rgb},
    suggest,
    view::{self, DlState, Download, TabInfo},
};
use cef::{rc::*, *};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    process::Command,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicI32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

/// Identifiants réservés aux trois vues de l'interface ; les onglets commencent à [`FIRST_TAB`].
pub const TOP: u32 = 1;
pub const SIDE: u32 = 2;
pub const POP: u32 = 3;
pub const FIRST_TAB: u32 = 10;
pub const SIDE_W: i32 = 236;
/// Hauteur courante de la barre du haut, lue par la mise en page de CEF.
pub static TOP_H: AtomicI32 = AtomicI32::new(120);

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
    Download(Download, Option<DownloadItemCallback>),
    Permission(u32, u64, String, String, PermissionPromptCallback),
    PermissionGone(u64),
    Media(u32, String, String, u32, MediaAccessCallback),
    Auth(u32, String, AuthCallback),
    DragRegions(Vec<DraggableRegion>),
    Relaunch(Vec<String>),
    Resized,
    Save,
    Tick,
    Idle(u32),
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
    struct Later { tick: bool }
    impl Task {
        fn execute(&self) { emit(if self.tick { Ev::Tick } else { Ev::Save }); }
    }
}

wrap_completion_callback! {
    struct Cleared;
    impl CompletionCallback {}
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
    capture: bool,
    error: Option<(String, String)>,
    /// La page d'erreur a remplacé la page en échec.
    error_shown: bool,
    probe: Option<Registration>,
}

impl Tab {
    fn new(id: u32, url: &str) -> Self {
        Self {
            info: TabInfo { id, url: url.into(), asleep: true, ..Default::default() },
            view: None,
            browser: None,
            used: Instant::now(),
            capture: false,
            error: None,
            error_shown: false,
            probe: None,
        }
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
}

#[derive(PartialEq)]
enum Popup {
    Closed,
    Suggestions,
    Menu,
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

struct App {
    store: Store,
    tabs: Vec<Tab>,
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
    closed: Vec<Link>,
    private: Option<RequestContext>,
    granted: HashSet<(String, u32)>,
    urls: Vec<String>,
    saving: bool,
    leaving: bool,
    fullscreen: bool,
}

impl App {
    fn new() -> Self {
        let store = Store::load(data_dir());
        CONFIG.write().expect("réglages").clone_from(&store.config);
        Self {
            store,
            tabs: Vec::new(),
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
            closed: Vec::new(),
            private: None,
            granted: HashSet::new(),
            urls: Vec::new(),
            saving: false,
            leaving: false,
            fullscreen: false,
        }
    }

    fn tab(&mut self, id: u32) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.info.id == id)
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
                post_delayed_task(ThreadId::UI, Some(&mut Later::new(true)), 60_000);
            }
            Ev::Window(window) => self.build(window),
            Ev::Created(id, browser) => {
                if let Some(ui) = self.ui(id) {
                    ui.browser = Some(browser);
                    return;
                }
                if let Some(tab) = self.tab(id) {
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
            Ev::Download(item, callback) => {
                match self.downloads.iter_mut().find(|(d, _)| d.id == item.id) {
                    Some(slot) => *slot = (item, callback),
                    None => self.downloads.push((item, callback)),
                }
                self.render_pages("downloads");
            }
            Ev::Permission(tab, id, origin, wants, callback) => {
                self.bands.push_back(Band::Permission(tab, id, origin, wants, callback));
            }
            Ev::PermissionGone(id) => self.bands.retain(|b| !matches!(b, Band::Permission(_, i, ..) if *i == id)),
            Ev::Media(tab, origin, wants, bits, callback) => {
                if self.granted.contains(&(origin.clone(), bits)) {
                    callback.cont(bits);
                } else {
                    self.bands.push_back(Band::Media(tab, origin, wants, bits, callback));
                }
            }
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
            Ev::Save => {
                self.saving = false;
                self.save();
            }
            Ev::Tick => {
                self.probe_idle();
                post_delayed_task(ThreadId::UI, Some(&mut Later::new(true)), 60_000);
            }
            Ev::Idle(id) => self.sleep(id),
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
        window.set_title(Some(&"Ferrox".into()));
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
        let session = std::mem::take(&mut self.store.session);
        if self.store.config.restore {
            for link in &session.tabs {
                let mut tab = Tab::new(NEXT_ID.fetch_add(1, Relaxed), &link.url);
                tab.info.title.clone_from(&link.title);
                self.tabs.push(tab);
            }
        }
        let urls = std::mem::take(&mut self.urls);
        for url in &urls {
            self.open(url, false, false, None);
        }
        if urls.is_empty() {
            match self.tabs.get(session.active).or(self.tabs.first()).map(|t| t.info.id) {
                Some(id) => self.activate(id),
                None => self.open(&self.home(), false, false, None),
            }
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
        for panel in [&self.middle, &self.content].into_iter().flatten() {
            panel.set_background_color(argb(&theme.bar));
        }
        if let Some(window) = &self.window {
            window.set_background_color(argb(&theme.bar));
        }
    }

    fn sync_dark_mode(&self) {
        let dark = self.store.config.current_theme().is_dark();
        let variant = if dark { ColorVariant::DARK } else { ColorVariant::LIGHT };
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

    fn insert(&mut self, tab: Tab, after: Option<u32>) {
        self.leaving = false;
        let at = after.and_then(|id| self.tabs.iter().position(|t| t.info.id == id));
        self.tabs.insert(at.map_or(self.tabs.len(), |i| i + 1), tab);
        self.save_soon();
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
        let Some(content) = self.content.clone() else { return };
        let Some(tab) = self.tab(id).filter(|t| t.view.is_none()) else { return };
        let (url, private) = (tab.info.url.clone(), tab.info.private);
        if private && self.private.is_none() {
            // Sans dossier de cache, tout reste en mémoire et disparaît avec le contexte.
            let context = request_context_create_context(Some(&RequestContextSettings::default()), None);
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
            old.used = Instant::now();
        }
        self.active = id;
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
        tab.used = Instant::now();
        let blank = tab.page() == Some("newtab");
        let view = tab.view.clone();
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

    /// Fermeture demandée : la page peut encore la refuser (formulaire non envoyé).
    fn close(&mut self, id: u32) {
        match self.tab(id).map(|t| t.browser.as_ref().and_then(ImplBrowser::host)) {
            Some(Some(host)) => host.close_browser(0),
            Some(None) => self.remove(id),
            None => {}
        }
    }

    fn remove(&mut self, id: u32) {
        let Some(index) = self.tabs.iter().position(|t| t.info.id == id) else { return };
        let tab = self.tabs.remove(index);
        self.detach(&tab);
        self.bands.retain(|b| b.tab() != id);
        if !tab.info.private && !tab.info.url.is_empty() && !self.leaving {
            self.closed.push(Link { url: tab.info.url.clone(), title: tab.info.title.clone(), ..Link::default() });
            if self.closed.len() > 25 {
                self.closed.remove(0);
            }
        }
        drop(tab);
        if !self.tabs.iter().any(|t| t.info.private) {
            self.private = None;
        }
        if self.tabs.is_empty() {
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
        } else if self.active == id && !self.leaving {
            let next = self.tabs[index.min(self.tabs.len() - 1)].info.id;
            self.activate(next);
        }
        self.save_soon();
    }

    fn detach(&self, tab: &Tab) {
        if let (Some(content), Some(view)) = (&self.content, &tab.view) {
            content.remove_child_view(Some(&mut View::from(view)));
        }
    }

    fn quit(&mut self) {
        self.save();
        self.leaving = true;
        let ids: Vec<u32> = self.tabs.iter().map(|t| t.info.id).collect();
        for id in ids {
            self.close(id);
        }
    }

    fn cycle(&mut self, step: usize) {
        if let Some(index) = self.tabs.iter().position(|t| t.info.id == self.active) {
            let next = self.tabs[(index + step) % self.tabs.len()].info.id;
            self.activate(next);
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
            t.info.id != active && !t.info.loading && !t.capture && !t.info.private && t.used.elapsed() >= limit
        };
        for tab in self.tabs.iter_mut().filter(idle) {
            let Some(host) = tab.browser.as_ref().and_then(ImplBrowser::host) else { continue };
            tab.probe = host.add_dev_tools_message_observer(Some(&mut Probe::new(tab.info.id)));
            let params = dictionary_value_create();
            if let Some(mut params) = params {
                params.set_string(Some(&"expression".into()), Some(&include_str!("../assets/inactif.js").into()));
                params.set_bool(Some(&"returnByValue".into()), 1);
                host.execute_dev_tools_method(0, Some(&"Runtime.evaluate".into()), Some(&mut params));
            }
        }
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
        tab.info.url.clone_from(&url);
        let private = tab.info.private;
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
        self.bands.iter().find(|b| b.tab() == self.active || b.tab() == 0)
    }

    fn refresh(&mut self) {
        if self.window.is_none() {
            return;
        }
        self.lay_out();
        let config = &self.store.config;
        let blank = TabInfo::default();
        let current = self.tabs.iter().find(|t| t.info.id == self.active).map_or(&blank, |t| &t.info);
        let infos: Vec<&TabInfo> = self.tabs.iter().map(|t| &t.info).collect();
        let running: Vec<i32> =
            self.downloads.iter().filter(|(d, _)| d.state == DlState::Running).map(|(d, _)| d.percent.max(0)).collect();
        let progress = match (self.downloads.is_empty(), running.len()) {
            (true, _) => None,
            (_, 0) => Some(100),
            (_, n) => Some(running.iter().sum::<i32>() / n as i32),
        };
        let band = match self.band() {
            None => String::new(),
            Some(Band::Find(_)) => view::find_band(),
            Some(Band::Permission(_, _, origin, wants, _) | Band::Media(_, origin, wants, ..)) => {
                view::permission_band(origin, wants)
            }
            Some(Band::Auth(_, host, ..)) => view::auth_band(host),
        };
        let mut top = vec![
            ("rangee", view::tab_row(config, &infos, self.active)),
            ("nav", view::nav_buttons(config, current)),
            ("etat", view::security(current)),
            ("etoile", view::star(self.store.is_bookmarked(&current.url))),
            ("outils", view::tools(config, progress)),
            ("favoris", view::bookmarks_bar(config, &self.store.bookmarks)),
        ];
        // « trouves » vit dans le bandeau : le recréer l'efface, il faut donc le renvoyer.
        if self.top.sent.get("bandeau") != Some(&band) {
            self.top.sent.remove("trouves");
        }
        top.push(("bandeau", band));
        let side = config.side_tabs.then(|| view::tab_column(&infos, self.active));
        self.top.push(top);
        self.top.push(vec![("trouves", self.found.clone())]);
        if let Some(side) = side {
            self.side.push(vec![("colonne", side)]);
        }
        match self.popup {
            Popup::Closed => {}
            Popup::Suggestions => {
                self.pop.push(vec![("pop", view::suggestions(&self.omni.items, self.omni.selected))]);
            }
            Popup::Menu => self.pop.push(vec![("pop", view::menu(!self.closed.is_empty()).0)]),
        }
    }

    /// `with_panel` : redessiner aussi le panneau de la page Nouvel onglet. Pas pendant un réglage :
    /// cela remplacerait le curseur que l'utilisateur est en train de déplacer.
    fn render(&self, tab: &Tab, with_panel: bool) {
        let html = match tab.page() {
            _ if tab.error.is_some() => {
                let (url, reason) = tab.error.as_ref().expect("vérifié");
                view::error(url, reason)
            }
            Some("newtab") => view::newtab(&self.store, tab.info.private),
            Some("settings") => view::settings(&self.store.config, &import::sources()),
            Some("history") => view::history(&self.store),
            Some("bookmarks") => view::bookmarks(&self.store),
            Some("downloads") => view::downloads(&self.downloads.iter().map(|d| d.0.clone()).collect::<Vec<_>>()),
            _ => return,
        };
        let mut regions = HashMap::from([("contenu", html)]);
        if with_panel && tab.page() == Some("newtab") && !tab.info.private {
            regions.insert("panneau", view::panel(&self.store.config));
        }
        run_in_tab(tab, &format!("window.F?.patch({})", json(&regions)));
    }

    /// Appelé quand la page est prête et quand le moteur l'a adoptée : l'ordre des deux varie.
    fn render_tab(&self, id: u32) {
        if let Some(tab) = self.tabs.iter().find(|t| t.info.id == id) {
            self.render(tab, true);
        }
    }

    fn render_pages(&self, name: &str) {
        for tab in self.tabs.iter().filter(|t| t.page() == Some(name)) {
            self.render(tab, false);
        }
    }

    fn render_settings(&self) {
        for tab in self.tabs.iter().filter(|t| matches!(t.page(), Some("settings" | "newtab"))) {
            self.render(tab, true);
        }
    }

    /// Répercute un changement de réglage partout, sans recharger quoi que ce soit.
    fn restyle(&mut self) {
        let config = &self.store.config;
        CONFIG.write().expect("réglages").clone_from(config);
        let script = |view: &str| {
            let css = view::css(config, view != "settings");
            format!("F.css({},{})", json(&css), json(&view::classes(config, view)))
        };
        for (ui, name) in [(&self.top, "haut"), (&self.side, "cote"), (&self.pop, "pop")] {
            run(ui.browser.as_ref(), &script(name));
        }
        for tab in &self.tabs {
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
        for tab in self.tabs.iter().filter(|t| matches!(t.page(), Some("settings" | "newtab"))) {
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

    fn focus_page(&mut self) {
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
            Some(Band::Permission(.., callback)) => {
                callback.cont(if yes { PermissionRequestResult::ACCEPT } else { PermissionRequestResult::DENY });
            }
            Some(Band::Media(_, origin, _, bits, callback)) => {
                if yes {
                    self.granted.insert((origin, bits));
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
                if let Some(link) = self.closed.pop() {
                    self.open(&link.url, false, false, Some(active));
                }
            }
            "fermer-actif" => self.close(active),
            "onglet-apres" => self.cycle(1),
            "onglet-avant" => self.cycle(self.tabs.len().max(1) - 1),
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
                self.focus_page();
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
            "quitter" => self.quit(),
            "bande-oui" => self.answer_band(true),
            "bande-non" => self.answer_band(false),
            _ => {
                if let Some(name) = action.strip_prefix("page:").filter(|n| is_page(n)) {
                    self.page(name);
                } else if let Some(n) = NUMBERS.iter().position(|k| *k == action) {
                    // Ctrl+9 va au dernier onglet, comme dans Chrome.
                    let tab = if n == 8 { self.tabs.last() } else { self.tabs.get(n) };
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
        }
        let same = |b: &Option<Browser>| b.as_ref().is_some_and(|b| b.identifier() == browser);
        let sender = self.tabs.iter().find(|t| same(&t.browser)).map(|t| t.info.id);
        let from = sender.unwrap_or(self.active);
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
                        if self.current().is_some_and(|t| t.info.shown_url().is_empty()) {
                            self.top.focus("url");
                        }
                    }
                }
                _ => {
                    self.history = (String::new(), view::HISTORY_STEP);
                    self.render_tab(from);
                }
            },
            "onglet" => self.activate(msg.id),
            "fermer" => self.close(msg.id),
            "deplacer" => {
                let place = |id: u32| self.tabs.iter().position(|t| t.info.id == id);
                if let (Some(a), Some(b)) = (place(msg.id), msg.v.parse().ok().and_then(place)) {
                    let tab = self.tabs.remove(a);
                    self.tabs.insert(b, tab);
                    self.save_soon();
                }
            }
            "menu" => {
                if self.popup == Popup::Menu {
                    self.close_popup();
                } else {
                    let width = 310;
                    self.show_popup(Popup::Menu, (msg.x - width).max(0), msg.y + 4, width, view::menu(true).1);
                }
            }
            "ouvrir" => self.go(self.active, &msg.v),
            "ouvrir-ici" => self.go(from, &msg.v),
            "ouvrir-fond" => self.open(&msg.v, false, true, Some(self.active)),
            "aller" => {
                let url = nav::resolve(&self.store.config, &msg.v);
                if !msg.v.trim().is_empty() && msg.k != "echap" {
                    self.go(from, &url);
                }
            }
            "reessayer" => {
                if let Some(url) = self.tab(from).and_then(|t| t.error.as_ref()).map(|e| e.0.clone()) {
                    self.go(from, &url);
                }
            }
            "omni" | "chercher" => {
                let private = self.current().is_none_or(|t| t.info.private);
                self.omni = Omni {
                    items: nav::suggest(&self.store, &msg.v),
                    _request: nav::suggest_url(&self.store.config, &msg.v)
                        .filter(|_| !private)
                        .and_then(|url| suggest::ask(&url, &msg.v)),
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
                let url = msg.v.parse().ok().and_then(|n: usize| self.omni.items.get(n)).map(|s| s.url.clone());
                self.close_popup();
                if let Some(url) = url {
                    self.go(from, &url);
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
                self.closed.clear();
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
            "fav-suppr" => {
                self.store.bookmarks.retain(|b| b.url != msg.v);
                self.render_pages("bookmarks");
                self.save_soon();
            }
            "dl-stop" => {
                if let Some((_, Some(callback))) = self.downloads.iter().find(|(d, _)| d.id == msg.id) {
                    callback.cancel();
                }
            }
            "dl-ouvrir" | "dl-dossier" => {
                if let Some((item, _)) = self.downloads.iter().find(|(d, _)| d.id == msg.id) {
                    open_path(&item.path, msg.a == "dl-dossier");
                }
            }
            "theme" => {
                self.store.config.theme = msg.v;
                self.theme_changed();
            }
            "module" => {
                modules::apply(&mut self.store.config, &msg.v);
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
                    self.update_settings(&[("themes", view::theme_grid(&self.store.config))]);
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
                let theme = serde_json::from_str::<Theme>(&msg.v).ok().filter(Theme::is_valid);
                let answer = if let Some(theme) = theme {
                    self.store.config.add_theme(theme);
                    self.theme_changed();
                    "Thème importé."
                } else {
                    "Texte non reconnu : il faut un nom et cinq couleurs au format #rrggbb."
                };
                self.update_settings(&[("retour", answer.into())]);
            }
            "fond" => {
                let answer = match scheme::adopt_wallpaper(msg.v == "film") {
                    Ok(video) => {
                        self.store.config.wallpaper = true;
                        self.store.config.wallpaper_video = video;
                        self.store.config.wallpaper_version += 1;
                        self.restyle();
                        self.render_settings();
                        return;
                    }
                    Err(error) => error,
                };
                self.update_settings(&[("retour-fond", view::esc(&answer))]);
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
            "importer" => {
                let source = import::sources().into_iter().find(|s| s.id == msg.v);
                self.import(source.ok_or("Profil introuvable.".into()).and_then(|s| import::read(&s)));
            }
            "import-fichier" => self.import(import::parse(&msg.v)),
            other => {
                if let Some(key) = other.strip_prefix("couleur:") {
                    // Pas « editeur » : remplacer le champ fermerait le sélecteur de couleur ouvert.
                    if self.set_color(key, &msg.v) {
                        self.restyle();
                        self.update_settings(&[
                            ("themes", view::theme_grid(&self.store.config)),
                            ("perso", view::theme_owner(&self.store.config)),
                        ]);
                    }
                } else if let Some(key) = other.strip_prefix("regler:") {
                    self.set(key, &msg.v);
                } else if let Some(name) = other.strip_prefix("ici:").filter(|n| is_page(n)) {
                    self.go(from, &format!("ferrox://{name}/"));
                } else {
                    if self.popup == Popup::Menu {
                        // Le menu disparaît : sans cela, le clavier resterait dans une vue cachée.
                        self.focus_page();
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
                    Some(item) if item.kind != "search" => item.url.clone(),
                    _ => self.omni.typed.clone(),
                };
                run(self.top.browser.as_ref(), &format!("F.url({},true)", json(&shown)));
            }
            "entree" | "alt-entree" | "maj-entree" => {
                let chosen = self.omni.selected.and_then(|n| self.omni.items.get(n)).map(|s| s.url.clone());
                let url = chosen.unwrap_or_else(|| nav::resolve(&self.store.config, value));
                self.close_popup();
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
                self.focus_page();
            }
            _ => {}
        }
    }

    fn import(&mut self, found: Result<import::Found, String>) {
        let answer = found.map(|found| import::merge(&mut self.store, found)).map(|(marks, pages)| {
            self.render_pages("bookmarks");
            self.render_pages("history");
            self.save_soon();
            format!("Importé : {marks} favoris et {pages} pages d’historique. Ce qui était déjà là n’a pas été doublé.")
        });
        self.update_settings(&[("retour-import", view::esc(&answer.unwrap_or_else(|error| error)))]);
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
        let shared = view::esc(&serde_json::to_string_pretty(self.store.config.current_theme()).unwrap_or_default());
        self.update_settings(&[
            ("themes", view::theme_grid(&self.store.config)),
            ("editeur", view::theme_editor(&self.store.config)),
            ("perso", view::theme_owner(&self.store.config)),
            ("partage", shared),
        ]);
    }

    fn set(&mut self, key: &str, value: &str) {
        let config = &mut self.store.config;
        let on = value == "true";
        let number = |max: u32| value.parse().unwrap_or(0).min(max);
        match key {
            "side_tabs" => config.side_tabs = on,
            "bookmarks_bar" => config.bookmarks_bar = on,
            "home_button" => config.home_button = on,
            "native_frame" => config.native_frame = on,
            "clock" => config.clock = on,
            "search" => config.search = on,
            "web_suggest" => config.web_suggest = on,
            "tiles" => config.tiles = on,
            "wallpaper" => config.wallpaper = on,
            "restore" => config.restore = on,
            "ask_download" => config.ask_download = on,
            "tab_style" => config.tab_style = value.into(),
            "font" => config.font = value.into(),
            "css" => config.css = value.into(),
            "engine" => config.engine = value.into(),
            "custom_engine" => config.custom_engine = value.trim().into(),
            "home" => config.home = value.trim().into(),
            "density" => config.density = number(2),
            "radius" => config.radius = number(20),
            "font_size" => config.font_size = number(18).max(11),
            "wallpaper_dim" => config.wallpaper_dim = number(90),
            "sleep_minutes" => config.sleep_minutes = number(1440),
            _ => return,
        }
        self.restyle();
    }

    // ------------------------------------------------------------ sauvegarde

    fn save_soon(&mut self) {
        if !self.saving {
            self.saving = true;
            post_delayed_task(ThreadId::UI, Some(&mut Later::new(false)), 2_000);
        }
    }

    fn save(&mut self) {
        if self.leaving {
            return; // la session a été figée avant la fermeture des onglets
        }
        let kept: Vec<&Tab> = self.tabs.iter().filter(|t| !t.info.private && !t.info.url.is_empty()).collect();
        self.store.session.active = kept.iter().position(|t| t.info.id == self.active).unwrap_or(0);
        self.store.session.tabs = kept
            .iter()
            .map(|t| Link { url: t.info.url.clone(), title: t.info.title.clone(), ..Link::default() })
            .collect();
        if let Err(error) = self.store.save() {
            eprintln!("Sauvegarde impossible dans {} : {error}", data_dir().display());
        }
    }
}

impl Band {
    /// Onglet concerné (0 : quel que soit l'onglet).
    fn tab(&self) -> u32 {
        match self {
            Band::Find(_) => 0,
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

wrap_dev_tools_message_observer! {
    struct Probe { id: u32 }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            _message_id: i32,
            success: i32,
            result: Option<&[u8]>,
        ) {
            let value: serde_json::Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or_default();
            if success != 0 && value["result"]["value"] == true {
                emit(Ev::Idle(self.id));
            }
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
