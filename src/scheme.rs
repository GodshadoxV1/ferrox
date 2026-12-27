//! Protocole interne `ferrox://` : sert l'interface et reçoit ses messages.
//!
//! Sécurité : le protocole est isolé (les sites ne peuvent ni l'afficher ni le lire) et chaque
//! message doit porter le jeton de la session, connu des seules pages internes.

use crate::{
    app::{Ev, emit},
    film::{self, Film, Webm},
    homes,
    store::{Config, data_dir},
    view,
};
use cef::{rc::*, sys::cef_scheme_options_t as opt, *};
use serde::Deserialize;
use std::{
    borrow::Cow,
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, PoisonError, RwLock},
};

pub const SCHEME: &str = "ferrox";
/// Copie des réglages lisible depuis le fil réseau de CEF.
pub static CONFIG: LazyLock<RwLock<Config>> = LazyLock::new(RwLock::default);
static TOKEN: LazyLock<String> = LazyLock::new(random);

/// 128 bits tirés du générateur du système.
fn random() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("générateur aléatoire du système");
    format!("{:032x}", u128::from_ne_bytes(bytes))
}

/// Message envoyé par l'interface.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Msg {
    pub a: String,
    pub v: String,
    pub k: String,
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
}

pub fn register(registrar: Option<&mut SchemeRegistrar>) {
    let options = opt::CEF_SCHEME_OPTION_STANDARD as i32
        | opt::CEF_SCHEME_OPTION_SECURE as i32
        | opt::CEF_SCHEME_OPTION_DISPLAY_ISOLATED as i32
        | opt::CEF_SCHEME_OPTION_CORS_ENABLED as i32
        | opt::CEF_SCHEME_OPTION_FETCH_ENABLED as i32;
    if let Some(registrar) = registrar {
        registrar.add_custom_scheme(Some(&SCHEME.into()), options);
    }
}

pub fn text(value: &CefStringUserfree) -> String {
    CefString::from(value).to_string()
}

wrap_scheme_handler_factory! {
    pub struct Factory;

    impl SchemeHandlerFactory {
        fn create(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _scheme: Option<&CefString>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let request = request?;
            let url = text(&request.url());
            let rest = url.strip_prefix("ferrox://")?;
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            let path = path.split(['?', '#']).next().unwrap_or_default();
            Some(match path {
                "api" => reply(receive(browser, request)),
                "fond" | "mini" | "son" => {
                    let range = text(&request.header_by_name(Some(&"Range".into())));
                    let (kind, id) = (path.to_owned(), url.split_once('?').map_or("", |p| p.1).to_owned());
                    Reply::new(Arc::new(Mutex::new(State::Todo(Box::new(move || media(&kind, &id, &range))))))
                }
                "capture-image" => {
                    // Elle peut montrer un onglet privé : pas sans le jeton de nos pages.
                    if url.split_once('?').is_none_or(|p| p.1 != TOKEN.as_str()) {
                        return Some(reply(Answer::status(403)));
                    }
                    let image = CAPTURE.lock().expect("capture").clone();
                    let status = if image.is_empty() { 404 } else { 200 };
                    let headers = vec![("Cache-Control", "no-store".into())];
                    let body = Body::Memory(Cursor::new(image));
                    reply(Answer { mime: "image/png", headers, body, ..Answer::status(status) })
                }
                "capture-fichier" => {
                    if !trusted(request) {
                        return Some(reply(Answer::status(403)));
                    }
                    let image = body(request);
                    Reply::new(Arc::new(Mutex::new(State::Todo(Box::new(move || {
                        let (status, text) = save_capture(&image).map_or_else(|e| (422, e), |path| (200, path));
                        let body = Body::Memory(Cursor::new(text.into_bytes()));
                        Answer { mime: "text/plain", body, ..Answer::status(status) }
                    })))))
                }
                "fond-debut" | "fond-suite" | "fond-mini" | "film-image" | "film-bloc" | "son-debut" => {
                    if !trusted(request) {
                        return Some(reply(Answer::status(403)));
                    }
                    let (step, body) = (path.to_owned(), body(request));
                    Reply::new(Arc::new(Mutex::new(State::Todo(Box::new(move || {
                        receive_wallpaper(&step, &url, &body).unwrap_or_else(|error| Answer {
                            status: 422,
                            mime: "text/plain",
                            body: Body::Memory(Cursor::new(error.into_bytes())),
                            ..Answer::status(422)
                        })
                    })))))
                }
                font if font.starts_with("poppins-") => {
                    let file: &[u8] = match font {
                        "poppins-400" => include_bytes!("../assets/police/poppins-400.woff2"),
                        "poppins-500" => include_bytes!("../assets/police/poppins-500.woff2"),
                        "poppins-600" => include_bytes!("../assets/police/poppins-600.woff2"),
                        _ => include_bytes!("../assets/police/poppins-700.woff2"),
                    };
                    let body = Body::Memory(Cursor::new(file.to_vec()));
                    reply(Answer { mime: "font/woff2", body, ..Answer::status(200) })
                }
                _ => reply(page(host)),
            })
        }
    }
}

/// Dernière capture. Jamais sur le disque tant que l'utilisateur ne l'enregistre pas.
pub static CAPTURE: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn save_capture(image: &[u8]) -> Result<String, String> {
    if !image.starts_with(b"\x89PNG") {
        return Err("Image invalide.".into());
    }
    let chosen = PathBuf::from(&CONFIG.read().expect("réglages").download_dir);
    let folder = if chosen.is_dir() { chosen } else { crate::store::downloads_dir() };
    let path = crate::store::unique_path(&folder, "Capture Ferrox.png");
    std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, image)).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

fn page(name: &str) -> Answer {
    let config = CONFIG.read().expect("réglages");
    let nonce = random();
    let dressed = if name == "newtab" { homes::dressed(&config) } else { Cow::Borrowed(&*config) };
    let css = view::css(&dressed, name != "settings");
    match view::shell(
        name,
        &css,
        &view::classes(&config, name),
        &TOKEN,
        &nonce,
        if config.language == "en" { "en" } else { "fr" },
    ) {
        Some(html) => {
            let policy = format!(
                "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; connect-src ferrox:; \
                 img-src ferrox: https: http: data:; media-src ferrox: blob:; font-src ferrox:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
            );
            let headers = vec![("Content-Security-Policy", policy)];
            Answer {
                mime: "text/html",
                headers,
                body: Body::Memory(Cursor::new(html.into_bytes())),
                ..Answer::status(200)
            }
        }
        None => Answer::status(404),
    }
}

fn trusted(request: &Request) -> bool {
    text(&request.method()) == "POST" && text(&request.header_by_name(Some(&"X-Ferrox".into()))) == *TOKEN
}

fn body(request: &Request) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(data) = request.post_data() {
        let mut parts = vec![None; data.element_count()];
        data.elements(Some(&mut parts));
        for part in parts.iter().flatten() {
            let start = body.len();
            body.resize(start + part.bytes_count(), 0);
            let read = part.bytes(body.len() - start, body[start..].as_mut_ptr());
            body.truncate(start + read);
        }
    }
    body
}

fn receive(browser: Option<&mut Browser>, request: &Request) -> Answer {
    if !trusted(request) {
        return Answer::status(403);
    }
    match (serde_json::from_slice(&body(request)), browser) {
        (Ok(msg), Some(browser)) => {
            emit(Ev::Ui(browser.identifier(), msg));
            Answer::status(204)
        }
        _ => Answer::status(400),
    }
}

// ---------------------------------------------------------------- fond d'écran

const MAX_WALLPAPER: u64 = 1_000_000_000;

/// Import en cours : le fichier reçu par morceaux, puis au besoin sa conversion.
#[derive(Default)]
struct Import {
    film: Option<Film>,
    duration: f64,
    webm: Option<Webm>,
}

static IMPORT: LazyLock<Mutex<Import>> = LazyLock::new(Mutex::default);

fn received() -> PathBuf {
    data_dir().join("fond.recu")
}

fn converted() -> PathBuf {
    data_dir().join("fond.film")
}

fn thumbnail() -> PathBuf {
    data_dir().join("fond.mini")
}

/// Fichier d'une bibliothèque. L'identifiant vient d'une page : des chiffres, rien d'autre.
pub fn library(kind: &str, id: &str) -> Option<PathBuf> {
    let number = !id.is_empty() && id.len() < 10 && id.bytes().all(|b| b.is_ascii_digit());
    number.then(|| match kind {
        "son" => data_dir().join("sons").join(id),
        "mini" => data_dir().join("fonds").join(format!("{id}.mini")),
        _ => data_dir().join("fonds").join(id),
    })
}

fn receive_wallpaper(step: &str, url: &str, body: &[u8]) -> Result<Answer, String> {
    let disk = |e: std::io::Error| format!("Enregistrement impossible : {e}");
    let mut import = IMPORT.lock().unwrap_or_else(PoisonError::into_inner);
    match step {
        "fond-debut" => {
            film::mime(body).ok_or("Format non reconnu. Utilisez une image, un GIF ou une vidéo WebM, MP4 ou MOV.")?;
            *import = Import::default();
            _ = std::fs::remove_file(thumbnail());
            std::fs::create_dir_all(data_dir()).and_then(|()| std::fs::write(received(), body)).map_err(disk)?;
        }
        "son-debut" => {
            film::sound_mime(body).ok_or("Format non reconnu. Utilisez un fichier MP3, OGG, FLAC ou WAV.")?;
            std::fs::create_dir_all(data_dir()).and_then(|()| std::fs::write(received(), body)).map_err(disk)?;
        }
        "fond-mini" => {
            if film::mime(body).is_none_or(|m| !m.starts_with("image/")) || body.len() > 1 << 20 {
                return Err("Vignette invalide.".into());
            }
            std::fs::write(thumbnail(), body).map_err(disk)?;
        }
        "fond-suite" => {
            let mut file = File::options().append(true).open(received()).map_err(disk)?;
            if file.metadata().map_err(disk)?.len() + body.len() as u64 > MAX_WALLPAPER {
                return Err("Fichier trop lourd : 1 Go au maximum.".into());
            }
            file.write_all(body).map_err(disk)?;
        }
        "film-image" => {
            if import.film.is_none() {
                let film = Film::open(&received())?;
                import.duration = film.duration();
                import.film = Some(film);
            }
            let film = import.film.as_mut().expect("ouvert ci-dessus");
            let total = film.total;
            let Some(image) = film.next()? else {
                if let Some(webm) = &mut import.webm {
                    webm.finish().map_err(disk)?;
                }
                return Ok(Answer::status(204));
            };
            let headers = vec![
                ("X-Largeur", image.width.to_string()),
                ("X-Hauteur", image.height.to_string()),
                ("X-Instant", image.time.to_string()),
                ("X-Total", total.to_string()),
                ("X-Duree", import.duration.to_string()),
            ];
            return Ok(Answer { headers, body: Body::Memory(Cursor::new(image.data)), ..Answer::status(200) });
        }
        _ => {
            let query = |key: &str| {
                let pairs = url.split_once('?').map_or("", |p| p.1).split('&');
                pairs.filter_map(|p| p.split_once('=')).find(|p| p.0 == key).and_then(|p| p.1.parse::<i64>().ok())
            };
            let (Some(time), Some(key)) = (query("t"), query("k")) else { return Err("Bloc invalide.".into()) };
            if import.webm.is_none() {
                let (w, h) = (query("l").unwrap_or(0) as u64, query("h").unwrap_or(0) as u64);
                import.webm = Some(Webm::create(&converted(), w, h, import.duration).map_err(disk)?);
            }
            import.webm.as_mut().expect("créé ci-dessus").block(time, key == 1, body).map_err(disk)?;
        }
    }
    Ok(Answer::status(204))
}

/// Range le fichier reçu (ou sa conversion) dans la bibliothèque, avec sa vignette. Rend vrai pour une vidéo.
pub fn adopt_wallpaper(id: &str, film: bool) -> Result<bool, String> {
    let mut import = IMPORT.lock().unwrap_or_else(PoisonError::into_inner);
    let finished = import.webm.as_mut().map(Webm::finish).transpose();
    *import = Import::default();
    let path = if film { converted() } else { received() };
    let mime = film::file_mime(&path).ok_or("Import incomplet.")?;
    let target = library("fond", id).ok_or("Numéro invalide.")?;
    finished
        .and_then(|_| std::fs::create_dir_all(target.parent().expect("dossier")))
        .and_then(|()| std::fs::rename(&path, &target))
        .map_err(|e| format!("Enregistrement impossible : {e}"))?;
    if let Some(mini) = library("mini", id) {
        _ = std::fs::rename(thumbnail(), mini);
    }
    if film {
        _ = std::fs::remove_file(received());
    }
    Ok(mime.starts_with("video/"))
}

pub fn adopt_sound(id: &str) -> Result<(), String> {
    let target = library("son", id).ok_or("Numéro invalide.")?;
    std::fs::create_dir_all(target.parent().expect("dossier"))
        .and_then(|()| std::fs::rename(received(), &target))
        .map_err(|e| format!("Enregistrement impossible : {e}"))
}

/// Une vidéo est demandée par plages d'octets : sans réponse 206, ni retour en arrière ni boucle fiable.
fn media(kind: &str, id: &str, range: &str) -> Answer {
    let Some(mut path) = library(kind, id) else { return Answer::status(404) };
    if kind == "mini" && !path.exists() {
        // Fond repris d'une version sans vignettes. Une vidéo, elle, n'a rien à montrer dans une image.
        path = library("fond", id).expect("vérifié");
        if film::file_mime(&path).is_none_or(|m| m.starts_with("video/")) {
            return Answer::status(404);
        }
    }
    let mime = if kind == "son" { film::file_sound_mime(&path) } else { film::file_mime(&path) };
    let (Some(mime), Ok(file)) = (mime, File::open(&path)) else { return Answer::status(404) };
    let total = file.metadata().map_or(0, |m| m.len());
    let mut answer = Answer { mime, headers: vec![("Accept-Ranges", "bytes".into())], ..Answer::status(200) };
    let mut size = total;
    if let Some((start, end)) = parse_range(range, total) {
        size = end - start + 1;
        answer.status = 206;
        answer.headers.push(("Content-Range", format!("bytes {start}-{end}/{total}")));
        // CEF avance lui-même jusqu'à `start`, par `skip`.
    }
    answer.body = Body::Disk(file, size);
    answer
}

fn parse_range(range: &str, total: u64) -> Option<(u64, u64)> {
    let (start, end) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (start, last) = (start.parse().ok()?, total.checked_sub(1)?);
    let end = if end.is_empty() { last } else { end.parse::<u64>().ok()?.min(last) };
    (start <= end).then_some((start, end))
}

// ---------------------------------------------------------------- réponses

enum Body {
    Memory(Cursor<Vec<u8>>),
    /// Fichier, et nombre d'octets restant à envoyer.
    Disk(File, u64),
}

pub struct Answer {
    status: i32,
    mime: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Body,
}

impl Answer {
    fn status(status: i32) -> Self {
        Self { status, mime: "text/plain", headers: Vec::new(), body: Body::Memory(Cursor::default()) }
    }
}

enum State {
    /// Travail long : exécuté dans `open`, que CEF appelle hors du fil réseau.
    Todo(Box<dyn FnOnce() -> Answer + Send>),
    Done(Answer),
}

fn reply(answer: Answer) -> ResourceHandler {
    Reply::new(Arc::new(Mutex::new(State::Done(answer))))
}

wrap_resource_handler! {
    struct Reply { state: Arc<Mutex<State>> }

    impl ResourceHandler {
        fn open(
            &self,
            _request: Option<&mut Request>,
            handle_request: Option<&mut i32>,
            _callback: Option<&mut Callback>,
        ) -> i32 {
            let mut state = self.state.lock().expect("réponse");
            let answer = match std::mem::replace(&mut *state, State::Done(Answer::status(500))) {
                State::Todo(job) => job(),
                State::Done(answer) => answer,
            };
            *state = State::Done(answer);
            if let Some(handle) = handle_request {
                *handle = 1;
            }
            1
        }

        fn response_headers(
            &self,
            response: Option<&mut Response>,
            response_length: Option<&mut i64>,
            _redirect_url: Option<&mut CefString>,
        ) {
            let state = self.state.lock().expect("réponse");
            let State::Done(answer) = &*state else { return };
            if let Some(response) = response {
                response.set_status(answer.status);
                response.set_mime_type(Some(&answer.mime.into()));
                response.set_charset(Some(&"utf-8".into()));
                response.set_header_by_name(Some(&"Cache-Control".into()), Some(&"no-store".into()), 1);
                for (name, value) in &answer.headers {
                    response.set_header_by_name(Some(&(*name).into()), Some(&value.as_str().into()), 1);
                }
            }
            if let Some(length) = response_length {
                *length = match &answer.body {
                    Body::Memory(data) => data.get_ref().len() as i64,
                    Body::Disk(_, size) => *size as i64,
                };
            }
        }

        /// Appelé par Chromium pour une demande partielle (« Range »), comme en font les vidéos.
        fn skip(
            &self,
            bytes_to_skip: i64,
            bytes_skipped: Option<&mut i64>,
            _callback: Option<&mut ResourceSkipCallback>,
        ) -> i32 {
            let mut state = self.state.lock().expect("réponse");
            let State::Done(answer) = &mut *state else { return 0 };
            let moved = match &mut answer.body {
                Body::Memory(data) => data.seek(SeekFrom::Current(bytes_to_skip)),
                Body::Disk(file, _) => file.seek(SeekFrom::Current(bytes_to_skip)),
            };
            if let Some(skipped) = bytes_skipped {
                *skipped = if moved.is_ok() { bytes_to_skip } else { -2 };
            }
            moved.is_ok().into()
        }

        fn read(
            &self,
            data_out: *mut u8,
            bytes_to_read: i32,
            bytes_read: Option<&mut i32>,
            _callback: Option<&mut ResourceReadCallback>,
        ) -> i32 {
            let mut state = self.state.lock().expect("réponse");
            let State::Done(answer) = &mut *state else { return 0 };
            // SAFETY : CEF fournit un tampon d'au moins `bytes_to_read` octets.
            let out = unsafe { std::slice::from_raw_parts_mut(data_out, usize::try_from(bytes_to_read).unwrap_or(0)) };
            let count = match &mut answer.body {
                Body::Memory(data) => data.read(out),
                Body::Disk(file, left) => {
                    let room = out.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
                    file.read(&mut out[..room]).inspect(|count| *left -= *count as u64)
                }
            }
            .unwrap_or(0);
            if let Some(read) = bytes_read {
                *read = count as i32;
            }
            i32::from(count > 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{library, parse_range};

    #[test]
    fn ranges_stay_inside_the_file() {
        assert_eq!(parse_range("bytes=0-", 10), Some((0, 9)));
        assert_eq!(parse_range("bytes=3-99", 10), Some((3, 9)));
        assert!(["", "bytes=10-", "bytes=5-2", "bytes=-3", "bytes=x-"].iter().all(|r| parse_range(r, 10).is_none()));
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    #[test]
    fn library_ids_cannot_leave_their_folder() {
        assert!(library("fond", "12").is_some_and(|p| p.ends_with("fonds/12")));
        assert!(["", "../x", "1/2", "a", "1.mini"].iter().all(|id| library("fond", id).is_none()));
    }
}
