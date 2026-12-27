//! Protocole interne `ferrox://` : sert l'interface et reçoit ses messages.
//!
//! Sécurité : le protocole est isolé (les sites ne peuvent ni l'afficher ni le lire) et chaque
//! message doit porter le jeton de la session, connu des seules pages internes.

use crate::{
    app::{Ev, emit},
    store::{Config, data_dir},
    view,
};
use cef::{rc::*, sys::cef_scheme_options_t as opt, *};
use serde::Deserialize;
use std::{
    hash::{BuildHasher, RandomState},
    sync::{Arc, LazyLock, Mutex, RwLock},
};

pub const SCHEME: &str = "ferrox";
/// Copie des réglages lisible depuis le fil réseau de CEF.
pub static CONFIG: LazyLock<RwLock<Config>> = LazyLock::new(RwLock::default);
static TOKEN: LazyLock<String> = LazyLock::new(random);

/// 128 bits tirés du générateur du système (clés de `RandomState`).
fn random() -> String {
    format!("{:016x}{:016x}", RandomState::new().hash_one(0), RandomState::new().hash_one(1))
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
                "api" => reply(receive(browser, request), "text/plain", String::new(), Vec::new()),
                "fond" => match std::fs::read(data_dir().join("fond")) {
                    Ok(image) => reply(200, "image/jpeg", String::new(), image),
                    Err(_) => reply(404, "text/plain", String::new(), Vec::new()),
                },
                _ => page(host),
            })
        }
    }
}

fn page(name: &str) -> ResourceHandler {
    let config = CONFIG.read().expect("réglages");
    let nonce = random();
    let css = view::css(&config, name != "settings");
    match view::shell(name, &css, &view::classes(&config, name), &TOKEN, &nonce) {
        Some(html) => {
            let policy = format!(
                "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; connect-src ferrox:; \
                 img-src ferrox: https: http: data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
            );
            reply(200, "text/html", policy, html.into_bytes())
        }
        None => reply(404, "text/html", String::new(), "Page Ferrox inconnue".into()),
    }
}

fn receive(browser: Option<&mut Browser>, request: &Request) -> i32 {
    let token = text(&request.header_by_name(Some(&"X-Ferrox".into())));
    if text(&request.method()) != "POST" || token != *TOKEN {
        return 403;
    }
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
    match (serde_json::from_slice(&body), browser) {
        (Ok(msg), Some(browser)) => {
            emit(Ev::Ui(browser.identifier(), msg));
            204
        }
        _ => 400,
    }
}

fn reply(status: i32, mime: &'static str, policy: String, body: Vec<u8>) -> ResourceHandler {
    Reply::new(status, mime, policy, Arc::new(body), Arc::default())
}

wrap_resource_handler! {
    struct Reply {
        status: i32,
        mime: &'static str,
        policy: String,
        body: Arc<Vec<u8>>,
        sent: Arc<Mutex<usize>>,
    }

    impl ResourceHandler {
        fn open(
            &self,
            _request: Option<&mut Request>,
            handle_request: Option<&mut i32>,
            _callback: Option<&mut Callback>,
        ) -> i32 {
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
            if let Some(response) = response {
                response.set_status(self.status);
                response.set_mime_type(Some(&self.mime.into()));
                response.set_charset(Some(&"utf-8".into()));
                response.set_header_by_name(Some(&"Cache-Control".into()), Some(&"no-store".into()), 1);
                if !self.policy.is_empty() {
                    let policy = CefString::from(self.policy.as_str());
                    response.set_header_by_name(Some(&"Content-Security-Policy".into()), Some(&policy), 1);
                }
            }
            if let Some(length) = response_length {
                *length = self.body.len() as i64;
            }
        }

        fn read(
            &self,
            data_out: *mut u8,
            bytes_to_read: i32,
            bytes_read: Option<&mut i32>,
            _callback: Option<&mut ResourceReadCallback>,
        ) -> i32 {
            let mut sent = self.sent.lock().expect("position");
            let count = (self.body.len() - *sent).min(usize::try_from(bytes_to_read).unwrap_or(0));
            // SAFETY : CEF fournit un tampon d'au moins `bytes_to_read` octets, et `count` y tient.
            unsafe { std::ptr::copy_nonoverlapping(self.body.as_ptr().add(*sent), data_out, count) };
            *sent += count;
            if let Some(read) = bytes_read {
                *read = count as i32;
            }
            i32::from(count > 0)
        }
    }
}
