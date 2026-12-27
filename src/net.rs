//! Petites requêtes faites par Ferrox lui-même, par la pile réseau de Chromium (proxy, HTTP/2 et cache compris).

use cef::{rc::*, *};
use std::sync::{Arc, Mutex};

const MAX: usize = 1 << 20;

type Done = Arc<Mutex<Option<Box<dyn FnOnce(Vec<u8>) + Send>>>>;

wrap_urlrequest_client! {
    struct Answer { done: Done, body: Arc<Mutex<Vec<u8>>>, max: usize }

    impl UrlrequestClient {
        fn on_download_data(&self, _request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            let mut body = self.body.lock().expect("réponse");
            if !data.is_null() && body.len() + data_length <= self.max {
                // CEF garantit `data_length` octets lisibles pendant l'appel.
                body.extend_from_slice(unsafe { std::slice::from_raw_parts(data, data_length) });
            }
        }

        fn on_request_complete(&self, _request: Option<&mut Urlrequest>) {
            let body = std::mem::take(&mut *self.body.lock().expect("réponse"));
            if let Some(done) = self.done.lock().expect("réponse").take() {
                done(body);
            }
        }
    }
}

/// `done` reçoit la réponse, vide en cas d'échec. Garder la valeur rendue : la perdre annule la requête.
/// Sans l'option `ALLOW_STORED_CREDENTIALS`, la requête part sans cookies et n'en garde aucun.
pub fn get(url: &str, done: impl FnOnce(Vec<u8>) + Send + 'static) -> Option<Urlrequest> {
    get_up_to(url, MAX, done)
}

/// Au-delà de `max` octets, la suite est ignorée.
pub fn get_up_to(url: &str, max: usize, done: impl FnOnce(Vec<u8>) + Send + 'static) -> Option<Urlrequest> {
    let mut request = request_create()?;
    request.set_url(Some(&url.into()));
    let done: Done = Arc::new(Mutex::new(Some(Box::new(done))));
    urlrequest_create(Some(&mut request), Some(&mut Answer::new(done, Arc::default(), max)), None)
}
