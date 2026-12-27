//! Rappels de CEF. Ils ne touchent jamais à l'état : ils le décrivent par des événements
//! ([`Ev`]) que la boucle de `app` traite un par un, sans réentrance possible.

use crate::langue::tr;
use crate::{
    app::{Ev, FIRST_TAB, Offer, PANEL_W, SIDE, SIDE_W, TOP, TOP_H, closed_now, emit, later, pump},
    downloads::{DlState, Download},
    keys,
    prism::Order,
    scheme::{CONFIG, text},
    shield,
    store::{downloads_dir, unique_path},
    view::{MAC, PAGES},
};
use cef::{rc::*, *};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed},
    },
};

pub static NEXT_ID: AtomicU32 = AtomicU32::new(FIRST_TAB);
/// Navigateurs vivants : l'application ne quitte qu'une fois tous détruits.
static LIVE: AtomicI32 = AtomicI32::new(0);
pub static QUITTING: AtomicBool = AtomicBool::new(false);
pub static FULLSCREEN: AtomicBool = AtomicBool::new(false);
/// Le menu est ouvert : Échap le ferme, où que soit le clavier.
pub static MENU: AtomicBool = AtomicBool::new(false);
/// Fenêtre surgissante en cours de création : onglet d'origine → (nouvel onglet, arrière-plan).
static POPUPS: LazyLock<Mutex<HashMap<u32, (u32, bool)>>> = LazyLock::new(Mutex::default);

/// Navigateur CEF → onglet. Une fenêtre surgissante partage le `Client` de son ouvreur : l'identifiant
/// porté par le client ne suffit donc pas.
static OWNERS: LazyLock<Mutex<HashMap<i32, u32>>> = LazyLock::new(Mutex::default);

/// Les réglages attendent les touches d'un nouveau raccourci.
pub static CAPTURE: Mutex<bool> = Mutex::new(false);
/// Adresses à télécharger sans passer par Prism : obtenues par un formulaire, ou déjà refusées par lui.
pub static DIRECT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
/// Dernière adresse passée en HTTPS, par onglet : un site qui renvoie en HTTP bouclerait sans fin.
static RAISED: LazyLock<Mutex<HashMap<u32, String>>> = LazyLock::new(Mutex::default);

fn owner(client: u32, browser: Option<&mut Browser>) -> u32 {
    let owners = OWNERS.lock().expect("navigateurs");
    browser.and_then(|b| owners.get(&b.identifier()).copied()).unwrap_or(client)
}

fn string(value: Option<&CefString>) -> String {
    value.map(CefString::to_string).unwrap_or_default()
}

fn is_main(frame: Option<&mut Frame>) -> bool {
    frame.is_some_and(|f| f.is_main() != 0)
}

wrap_client! {
    pub struct TabClient { id: u32 }

    impl Client {
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> { Some(Menus::new(self.id)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(Displays::new(self.id)) }
        fn download_handler(&self) -> Option<DownloadHandler> { Some(Downloads::new(self.id)) }
        fn drag_handler(&self) -> Option<DragHandler> { Some(Drags::new(self.id)) }
        fn find_handler(&self) -> Option<FindHandler> { Some(Finds::new()) }
        fn focus_handler(&self) -> Option<FocusHandler> { Some(Focuses::new(self.id)) }
        fn permission_handler(&self) -> Option<PermissionHandler> { Some(Permissions::new(self.id)) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(Keys::new()) }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(Lives::new(self.id)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(Loads::new(self.id)) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(Requests::new(self.id)) }
    }
}

wrap_display_handler! {
    struct Displays { id: u32 }

    impl DisplayHandler {
        fn on_address_change(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if is_main(frame) {
                emit(Ev::Address(owner(self.id, browser), string(url)));
            }
        }

        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            emit(Ev::Title(owner(self.id, browser), string(title)));
        }

        fn on_favicon_urlchange(&self, browser: Option<&mut Browser>, icon_urls: Option<&mut CefStringList>) {
            let first = icon_urls.and_then(|list| std::mem::take(list).into_iter().next());
            emit(Ev::Icon(owner(self.id, browser), first.unwrap_or_default()));
        }

        fn on_fullscreen_mode_change(&self, browser: Option<&mut Browser>, fullscreen: i32) {
            emit(Ev::Fullscreen(fullscreen != 0));
        }

        fn on_media_access_change(&self, browser: Option<&mut Browser>, video: i32, audio: i32) {
            emit(Ev::Capture(owner(self.id, browser), video != 0 || audio != 0));
        }
    }
}

wrap_load_handler! {
    struct Loads { id: u32 }

    impl LoadHandler {
        fn on_loading_state_change(&self, browser: Option<&mut Browser>, loading: i32, back: i32, forward: i32) {
            emit(Ev::Loading(owner(self.id, browser), loading != 0, back != 0, forward != 0));
        }

        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let aborted = Errorcode::from(sys::cef_errorcode_t::ERR_ABORTED);
            if is_main(frame) && error_code != aborted {
                emit(Ev::Failed(owner(self.id, browser), string(failed_url), string(error_text)));
            }
        }
    }
}

wrap_life_span_handler! {
    struct Lives { id: u32 }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            _target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // Sans geste de l'utilisateur, c'est une publicité : bloquée.
            let opener = owner(self.id, browser);
            if user_gesture == 0 || opener < FIRST_TAB {
                return 1;
            }
            // Le lien `window.opener` est conservé : les connexions « via Google » en dépendent.
            let id = NEXT_ID.fetch_add(1, Relaxed);
            let background = target_disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB;
            POPUPS.lock().expect("surgissantes").insert(opener, (id, background));
            0
        }

        fn on_after_created(&self, _browser: Option<&mut Browser>) {
            LIVE.fetch_add(1, Relaxed);
        }

        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            let id = owner(self.id, browser);
            if id < FIRST_TAB {
                return 0;
            }
            // 1 : CEF ne doit pas fermer la fenêtre entière, l'application retire l'onglet elle-même.
            emit(Ev::Closing(id));
            1
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                OWNERS.lock().expect("navigateurs").remove(&browser.identifier());
            }
            if LIVE.fetch_sub(1, Relaxed) == 1 && QUITTING.load(Relaxed) {
                quit_message_loop();
            }
        }
    }
}

wrap_request_handler! {
    struct Requests { id: u32 }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: i32,
            is_redirect: i32,
        ) -> i32 {
            let Some(request) = request else { return 0 };
            let url = text(&request.url());
            if self.id < FIRST_TAB {
                // Déposer un lien sur la barre d'outils ne doit pas la remplacer par un site.
                return i32::from(!url.starts_with("ferrox://"));
            }
            if !is_main(frame) || !url.starts_with("http") {
                return 0;
            }
            let id = owner(self.id, browser);
            let config = CONFIG.read().expect("réglages");
            if closed_now(&url, &config.focus_sites) {
                emit(Ev::Shut(id, url));
                return 1;
            }
            let safe = shield::upgrade(&url).filter(|_| config.https_only && text(&request.method()) == "GET");
            let Some(safe) = safe else { return 0 };
            let again = RAISED.lock().expect("adresses").insert(id, url.clone()).as_ref() == Some(&url);
            if again && is_redirect != 0 {
                emit(Ev::Upgraded(id, url));
                emit(Ev::Failed(id, safe, "ce site renvoie vers une adresse non chiffrée".into()));
            } else {
                emit(Ev::Upgraded(id, url));
                emit(Ev::Go(id, safe));
            }
            1
        }

        fn on_open_urlfrom_tab(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
        ) -> i32 {
            let background = target_disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB;
            emit(Ev::Open(owner(self.id, browser), string(target_url), background));
            1
        }

        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            is_navigation: i32,
            _is_download: i32,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut i32>,
        ) -> Option<ResourceRequestHandler> {
            let request = request?;
            let url = text(&request.url());
            let page = is_navigation != 0 && is_main(frame);
            if page {
                return (url.starts_with("mailto:") || url.starts_with("tel:")).then(External::new);
            }
            if self.id < FIRST_TAB {
                return None;
            }
            let site = text(&request.first_party_for_cookies());
            let config = CONFIG.read().expect("réglages");
            if !config.block_trackers || config.rules.get(shield::site(&site)).is_some_and(|r| r.free) {
                return None;
            }
            shield::tracker(&url, &site).map(|domain| Blocked::new(owner(self.id, browser), domain))
        }

        fn auth_credentials(
            &self,
            browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            _is_proxy: i32,
            host: Option<&CefString>,
            _port: i32,
            _realm: Option<&CefString>,
            _scheme: Option<&CefString>,
            callback: Option<&mut AuthCallback>,
        ) -> i32 {
            let Some(callback) = callback else { return 0 };

            emit(Ev::Auth(owner(self.id, browser), string(host), callback.clone()));
            1
        }

        fn on_render_process_terminated(
            &self,
            browser: Option<&mut Browser>,
            _status: TerminationStatus,
            _error_code: i32,
            _error_string: Option<&CefString>,
        ) {
            emit(Ev::Crashed(owner(self.id, browser)));
        }
    }
}

// Requête vers un traqueur : annulée avant de partir.
wrap_resource_request_handler! {
    struct Blocked { tab: u32, domain: String }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            if shield::count(self.tab, &self.domain) {
                later(Ev::Tally, 500); // une page en bloque des dizaines d'un coup
            }
            ReturnValue::CANCEL
        }
    }
}

wrap_resource_request_handler! {
    struct External;

    impl ResourceRequestHandler {
        fn on_protocol_execution(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            allow_os_execution: Option<&mut i32>,
        ) {
            if let Some(allow) = allow_os_execution {
                *allow = 1;
            }
        }
    }
}

/// Identité de ce Chromium, telle qu'il la donne aux sites : Prism doit se présenter comme lui.
fn agent() -> String {
    let system = if MAC {
        "Macintosh; Intel Mac OS X 10_15_7"
    } else if cfg!(target_os = "windows") {
        "Windows NT 10.0; Win64; x64"
    } else {
        "X11; Linux x86_64"
    };
    format!(
        "Mozilla/5.0 ({system}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
        sys::CHROME_VERSION_MAJOR
    )
}

/// Dossier d'un fichier : celui choisi pour le site, sinon celui de Ferrox, puis un sous-dossier selon le type.
fn download_folder(page: &str, name: &str) -> PathBuf {
    let config = CONFIG.read().expect("réglages");
    if let Some(rule) = config.rules.get(shield::site(page)).filter(|r| Path::new(&r.folder).is_dir()) {
        return PathBuf::from(&rule.folder);
    }
    let chosen = PathBuf::from(&config.download_dir);
    let folder = if chosen.is_dir() { chosen } else { downloads_dir() };
    if !config.sort_downloads {
        return folder;
    }
    let sorted = folder.join(crate::downloads::folder(Path::new(name)));
    if std::fs::create_dir_all(&sorted).is_ok() { sorted } else { folder }
}

// Supprime les cookies d'un site et de ses sous-domaines.
wrap_cookie_visitor! {
    pub struct Forget { site: String }

    impl CookieVisitor {
        fn visit(&self, cookie: Option<&Cookie>, _count: i32, _total: i32, delete_cookie: Option<&mut i32>) -> i32 {
            let domain = cookie.map(|c| c.domain.to_string()).unwrap_or_default();
            if let Some(delete) = delete_cookie {
                *delete = shield::belongs(&domain, &self.site).into();
            }
            1
        }
    }
}

wrap_download_handler! {
    struct Downloads { id: u32 }

    impl DownloadHandler {
        // La crate `cef` répond 0 par défaut là où CEF répond oui en C++ (idem `can_*` de la fenêtre).
        fn can_download(&self, _browser: Option<&mut Browser>, url: Option<&CefString>, method: Option<&CefString>) -> i32 {
            // La réponse à un formulaire ne se redemande pas par sa seule adresse.
            if string(method) != "GET" {
                DIRECT.lock().expect("téléchargements").insert(string(url));
            }
            1
        }

        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            let (Some(callback), Some(item)) = (callback, item) else { return 0 };
            let page = browser.as_deref().and_then(ImplBrowser::main_frame).map(|f| text(&f.url())).unwrap_or_default();
            let name = string(suggested_name);
            let path = unique_path(&download_folder(&page, &name), &name);
            let (ask, prism) = {
                let config = CONFIG.read().expect("réglages");
                (config.ask_download, config.prism)
            };
            let (url, last) = (text(&item.original_url()), text(&item.url()));
            let direct = {
                let mut direct = DIRECT.lock().expect("téléchargements");
                direct.remove(&url) | direct.remove(&last)
            };
            if prism && !direct && url.starts_with("http") && last.starts_with("http") {
                let order = Order {
                    url,
                    final_url: last,
                    name, // sans « (1) » : Prism a son propre dossier
                    referrer: if page.starts_with("http") { page } else { String::new() },
                    cookies: String::new(),
                    agent: agent(),
                    mime: text(&item.mime_type()),
                    size: item.total_bytes(),
                };
                emit(Ev::Offer(owner(self.id, browser), Offer { id: item.id(), order, path, ask, start: callback.clone() }));
            } else {
                callback.cont(Some(&path.to_string_lossy().as_ref().into()), ask.into());
            }
            1
        }

        fn on_download_updated(
            &self,
            browser: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = item else { return };
            let state = if item.is_complete() != 0 {
                DlState::Done
            } else if item.is_canceled() != 0 || item.is_interrupted() != 0 {
                DlState::Failed
            } else {
                DlState::Running
            };
            let download = Download {
                id: item.id(),
                url: text(&item.original_url()),
                path: text(&item.full_path()).into(),
                received: item.received_bytes(),
                total: item.total_bytes(),
                speed: item.current_speed(),
                state,
                error: if item.is_canceled() != 0 { "Annulé".into() } else { interruption(item.interrupt_reason()) },
                ..Download::default()
            };
            emit(Ev::Download(owner(self.id, browser), download, callback.cloned()));
        }
    }
}

/// Ce qui a interrompu un téléchargement, dit simplement.
fn interruption(reason: DownloadInterruptReason) -> String {
    let code = i32::try_from(reason.get_raw()).unwrap_or(0);
    match code {
        0 => "",
        3 => "Plus de place sur le disque",
        2 => "Écriture refusée dans ce dossier",
        7 => "Fichier bloqué par le système",
        1..20 => "Écriture impossible sur le disque",
        20..30 => "Connexion perdue",
        33 => "Fichier introuvable sur le site",
        34..=36 => "Le site a refusé l’accès au fichier",
        30..40 => "Réponse anormale du site",
        40 => "Annulé",
        50 => "Interrompu par un arrêt du navigateur",
        _ => "Interrompu",
    }
    .into()
}

fn wants(bits: u32, names: &[(u32, &str)]) -> String {
    let list: Vec<&str> = names.iter().filter(|(bit, _)| bits & bit != 0).map(|(_, name)| *name).collect();
    if list.is_empty() { "un accès particulier".into() } else { list.join(", ") }
}

wrap_permission_handler! {
    struct Permissions { id: u32 }

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> i32 {
            let Some(callback) = callback else { return 0 };
            let names = [(1, "votre micro"), (2, "votre caméra"), (4, "le son de l’ordinateur"), (8, "voir votre écran")];
            let text = wants(requested_permissions, &names);
            emit(Ev::Media(owner(self.id, browser), string(requesting_origin), text, requested_permissions, callback.clone()));
            1
        }

        fn on_show_permission_prompt(
            &self,
            browser: Option<&mut Browser>,
            prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> i32 {
            use sys::cef_permission_request_types_t as p;
            let Some(callback) = callback else { return 0 };
            let names = [
                (p::CEF_PERMISSION_TYPE_CAMERA_STREAM as u32, "votre caméra"),
                (p::CEF_PERMISSION_TYPE_MIC_STREAM as u32, "votre micro"),
                (p::CEF_PERMISSION_TYPE_GEOLOCATION as u32, "votre position"),
                (p::CEF_PERMISSION_TYPE_NOTIFICATIONS as u32, "envoyer des notifications"),
                (p::CEF_PERMISSION_TYPE_CLIPBOARD as u32, "lire le presse-papiers"),
                (p::CEF_PERMISSION_TYPE_MULTIPLE_DOWNLOADS as u32, "télécharger plusieurs fichiers"),
                (p::CEF_PERMISSION_TYPE_LOCAL_NETWORK as u32, "les appareils de votre réseau local"),
                (p::CEF_PERMISSION_TYPE_LOOPBACK_NETWORK as u32, "les services de cet ordinateur"),
                (p::CEF_PERMISSION_TYPE_FILE_SYSTEM_ACCESS as u32, "modifier des fichiers"),
                (p::CEF_PERMISSION_TYPE_STORAGE_ACCESS as u32, "ses cookies sur ce site"),
                (p::CEF_PERMISSION_TYPE_LOCAL_FONTS as u32, "la liste de vos polices"),
                (p::CEF_PERMISSION_TYPE_MIDI_SYSEX as u32, "vos appareils MIDI"),
                (p::CEF_PERMISSION_TYPE_POINTER_LOCK as u32, "capturer la souris"),
                (p::CEF_PERMISSION_TYPE_KEYBOARD_LOCK as u32, "capturer le clavier"),
            ];
            let text = wants(requested_permissions, &names);
            emit(Ev::Permission(owner(self.id, browser), prompt_id, string(requesting_origin), text, callback.clone()));
            1
        }

        fn on_dismiss_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            prompt_id: u64,
            _result: PermissionRequestResult,
        ) {
            emit(Ev::PermissionGone(prompt_id));
        }
    }
}

wrap_find_handler! {
    struct Finds;

    impl FindHandler {
        fn on_find_result(
            &self,
            _browser: Option<&mut Browser>,
            _identifier: i32,
            count: i32,
            _selection: Option<&Rect>,
            active: i32,
            _final_update: i32,
        ) {
            emit(Ev::Found(active, count));
        }
    }
}

wrap_focus_handler! {
    struct Focuses { id: u32 }

    impl FocusHandler {
        fn on_got_focus(&self, browser: Option<&mut Browser>) {
            emit(Ev::Focused(owner(self.id, browser)));
        }
    }
}

wrap_drag_handler! {
    struct Drags { id: u32 }

    impl DragHandler {
        fn on_draggable_regions_changed(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            regions: Option<&[DraggableRegion]>,
        ) {
            if self.id == TOP {
                emit(Ev::DragRegions(regions.map(<[_]>::to_vec).unwrap_or_default()));
            }
        }
    }
}

// ---------------------------------------------------------------- clavier

#[cfg(target_os = "linux")]
type OsEvent<'a> = Option<&'a mut sys::XEvent>;
#[cfg(target_os = "windows")]
type OsEvent<'a> = Option<&'a mut sys::MSG>;
#[cfg(target_os = "macos")]
type OsEvent<'a> = *mut u8;

wrap_keyboard_handler! {
    struct Keys;

    impl KeyboardHandler {
        /// Avant la page : uniquement les raccourcis qu'un site ne doit pas pouvoir confisquer.
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: OsEvent<'_>,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            handle(event, true)
        }

        /// Après la page : Ctrl+F, Ctrl+P… restent utilisables par les applications web.
        fn on_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: OsEvent<'_>,
        ) -> i32 {
            handle(event, false)
        }
    }
}

fn handle(event: Option<&KeyEvent>, reserved: bool) -> i32 {
    let Some(event) = event.filter(|e| e.type_ == KeyEventType::RAWKEYDOWN) else { return 0 };
    if reserved && event.windows_key_code == 0x1B && MENU.load(Relaxed) {
        emit(Ev::Act("menu-fermer"));
        return 1;
    }
    if reserved && event.windows_key_code == 0x1B && FULLSCREEN.load(Relaxed) {
        emit(Ev::Act("quitter-plein-ecran"));
        return 1;
    }
    if *CAPTURE.lock().expect("raccourci") {
        // Une touche de modification seule n'est que le début de la combinaison.
        let escape = event.windows_key_code == 0x1B;
        let combo = keys::combo(event.windows_key_code, event.modifiers).filter(|_| !escape);
        if reserved && (escape || combo.is_some()) {
            emit(Ev::Key(combo.unwrap_or_default()));
        }
        return 1;
    }
    let found = keys::find(&CONFIG.read().expect("réglages").keys, event.windows_key_code, event.modifiers);
    match found {
        Some((action, first)) if first == reserved => {
            emit(Ev::Act(action));
            1
        }
        _ => 0,
    }
}

// ---------------------------------------------------------------- menu contextuel

const M_LINK_TAB: i32 = 26_500;
const M_LINK_COPY: i32 = 26_501;
const M_IMAGE_TAB: i32 = 26_502;
const M_IMAGE_SAVE: i32 = 26_503;
const M_SEARCH: i32 = 26_504;
const M_INSPECT: i32 = 26_505;

wrap_context_menu_handler! {
    struct Menus { id: u32 }

    impl ContextMenuHandler {
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            let (Some(params), Some(model)) = (params, model) else { return };
            if self.id < FIRST_TAB {
                if params.is_editable() == 0 {
                    model.clear();
                }
                return;
            }
            let mut items: Vec<(i32, String)> = Vec::new();
            if !text(&params.link_url()).is_empty() {
                items.push((M_LINK_TAB, tr("Ouvrir le lien dans un nouvel onglet").into()));
                items.push((M_LINK_COPY, tr("Copier l’adresse du lien").into()));
            }
            if params.has_image_contents() != 0 {
                items.push((M_IMAGE_TAB, tr("Ouvrir l’image dans un nouvel onglet").into()));
                items.push((M_IMAGE_SAVE, tr("Enregistrer l’image").into()));
            }
            let selected = text(&params.selection_text());
            if !selected.trim().is_empty() {
                let mut short: String = selected.trim().chars().take(30).collect();
                if short.len() < selected.trim().len() {
                    short.push('…');
                }
                items.push((M_SEARCH, tr("Rechercher « {} »").replace("{}", &short.replace('&', "&&"))));
            }
            let count = items.len();
            for (index, (id, label)) in items.into_iter().enumerate() {
                model.insert_item_at(index, id, Some(&label.as_str().into()));
            }
            if count > 0 && model.count() > count {
                model.insert_separator_at(count);
            }
            model.add_separator();
            model.add_item(M_INSPECT, Some(&tr("Inspecter").into()));
        }

        fn on_context_menu_command(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            command_id: i32,
            _event_flags: EventFlags,
        ) -> i32 {
            let (Some(params), Some(browser)) = (params, browser) else { return 0 };
            let Some(host) = browser.host() else { return 0 };
            let id = owner(self.id, Some(browser));
            match command_id {
                M_LINK_TAB => emit(Ev::Open(id, text(&params.link_url()), true)),
                M_LINK_COPY => emit(Ev::Copy(text(&params.unfiltered_link_url()))),
                M_IMAGE_TAB => emit(Ev::Open(id, text(&params.source_url()), true)),
                M_IMAGE_SAVE => host.start_download(Some(&CefString::from(&params.source_url()))),
                M_SEARCH => emit(Ev::Search(id, text(&params.selection_text()))),
                M_INSPECT => {
                    let at = Point { x: params.xcoord(), y: params.ycoord() };
                    host.show_dev_tools(None, None, None, Some(&at));
                }
                _ => return 0,
            }
            1
        }
    }
}

// ---------------------------------------------------------------- vues

wrap_browser_view_delegate! {
    pub struct TabView { id: u32 }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            // Une dimension nulle ferait ignorer l'autre ; l'étirement vient de la mise en page.
            match self.id {
                TOP => Size { width: 1, height: TOP_H.load(Relaxed) },
                SIDE => Size { width: SIDE_W, height: 1 },
                _ => Size::default(),
            }
        }
    }

    impl BrowserViewDelegate {
        fn on_browser_created(&self, _view: Option<&mut BrowserView>, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                OWNERS.lock().expect("navigateurs").insert(browser.identifier(), self.id);
                emit(Ev::Created(self.id, browser.clone()));
            }
        }

        fn delegate_for_popup_browser_view(
            &self,
            _view: Option<&mut BrowserView>,
            _settings: Option<&BrowserSettings>,
            _client: Option<&mut Client>,
            is_devtools: i32,
        ) -> Option<BrowserViewDelegate> {
            if is_devtools != 0 {
                return Some(TabView::new(0));
            }
            let id = POPUPS.lock().expect("surgissantes").get(&self.id)?.0;
            Some(TabView::new(id))
        }

        fn on_popup_browser_view_created(
            &self,
            _view: Option<&mut BrowserView>,
            popup: Option<&mut BrowserView>,
            is_devtools: i32,
        ) -> i32 {
            // À rattacher tout de suite : sans référence CEF détruit le navigateur en cours de création,
            // et hors de la fenêtre sa page ne démarre jamais.
            if let (0, Some(popup)) = (is_devtools, popup)
                && let Some((id, background)) = POPUPS.lock().expect("surgissantes").remove(&self.id)
            {
                emit(Ev::Popup(self.id, id, background, popup.clone()));
                pump();
            }
            i32::from(is_devtools == 0)
        }

        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::ALLOY
        }
    }
}

// Panneau de droite : sa largeur est un réglage.
wrap_panel_delegate! {
    pub struct Dock {}

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: PANEL_W.load(Relaxed), height: 1 }
        }
    }

    impl PanelDelegate {}
}

wrap_window_delegate! {
    pub struct MainWindow { frameless: bool }

    impl ViewDelegate {
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 520, height: 380 }
        }

        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1280, height: 820 }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            if let Some(window) = window {
                emit(Ev::Window(window.clone()));
            }
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            QUITTING.store(true, Relaxed);
            if LIVE.load(Relaxed) == 0 {
                quit_message_loop();
            }
        }

        fn on_window_bounds_changed(&self, _window: Option<&mut Window>, _bounds: Option<&Rect>) {
            emit(Ev::Resized);
        }

        fn can_resize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            if QUITTING.load(Relaxed) {
                return 1;
            }
            // Laisse aux pages la possibilité de demander confirmation avant de tout fermer.
            emit(Ev::Act("quitter"));
            0
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 {
            self.frameless.into()
        }

        fn with_standard_window_buttons(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn titlebar_height(&self, _window: Option<&mut Window>, height: Option<&mut f32>) -> i32 {
            match height {
                Some(height) if self.frameless && MAC => {
                    *height = 42.0;
                    1
                }
                _ => 0,
            }
        }

        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::ALLOY
        }
    }
}

/// Une page interne connue ? Les autres hôtes `ferrox://` sont réservés à l'interface.
pub fn is_page(name: &str) -> bool {
    PAGES.iter().any(|p| p.0 == name)
}
