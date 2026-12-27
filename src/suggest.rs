//! Suggestions de Google, demandées par la pile réseau de Chromium (proxy, HTTP/2 et cache compris).

use crate::{
    app::{Ev, emit},
    nav,
};
use cef::{rc::*, *};
use std::sync::{Arc, Mutex};

const MAX: usize = 64 << 10;

wrap_urlrequest_client! {
    struct Answer { typed: String, body: Arc<Mutex<Vec<u8>>> }

    impl UrlrequestClient {
        fn on_download_data(&self, _request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            let mut body = self.body.lock().expect("suggestions");
            if !data.is_null() && body.len() + data_length <= MAX {
                // CEF garantit `data_length` octets lisibles pendant l'appel.
                body.extend_from_slice(unsafe { std::slice::from_raw_parts(data, data_length) });
            }
        }

        fn on_request_complete(&self, _request: Option<&mut Urlrequest>) {
            let found = nav::parse_suggest(&self.body.lock().expect("suggestions"));
            if !found.is_empty() {
                emit(Ev::Suggested(self.typed.clone(), found));
            }
        }
    }
}

/// Sans l'option `ALLOW_STORED_CREDENTIALS`, la requête part sans cookies et n'en garde aucun.
pub fn ask(url: &str, typed: &str) -> Option<Urlrequest> {
    let mut request = request_create()?;
    request.set_url(Some(&url.into()));
    urlrequest_create(Some(&mut request), Some(&mut Answer::new(typed.into(), Arc::default())), None)
}
