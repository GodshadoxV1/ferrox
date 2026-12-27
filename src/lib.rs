//! Ferrox : navigateur Chromium personnalisable.

mod app;
mod film;
mod handlers;
mod import;
#[cfg(target_os = "macos")]
mod mac;
mod modules;
mod nav;
mod scheme;
mod store;
mod suggest;
mod view;

use app::{Ev, emit};
use cef::{args::Args, rc::*, *};
use std::path::Path;

wrap_app! {
    struct Ferrox;

    impl App {
        fn on_before_command_line_processing(&self, _process: Option<&CefString>, line: Option<&mut CommandLine>) {
            // Sans cette option, les demandes de mot de passe HTTP vont à une boîte Chrome absente ici.
            if let Some(line) = line {
                line.append_switch(Some(&"disable-chrome-login-prompt".into()));
            }
        }

        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            scheme::register(registrar);
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(Process::new())
        }
    }
}

wrap_browser_process_handler! {
    struct Process;

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            emit(Ev::Ready(urls(command_line_get_global().as_ref())));
        }

        fn on_already_running_app_relaunch(&self, line: Option<&mut CommandLine>, _dir: Option<&CefString>) -> i32 {
            emit(Ev::Relaunch(urls(line.as_deref())));
            1
        }
    }
}

/// Adresses et fichiers passés au lancement (navigateur par défaut, « Ouvrir avec »).
fn urls(line: Option<&CommandLine>) -> Vec<String> {
    let mut list = CefStringList::new();
    if let Some(line) = line {
        line.arguments(Some(&mut list));
    }
    list.into_iter()
        .filter_map(|arg| match nav::as_url(&arg) {
            _ if Path::new(&arg).is_absolute() => Some(file_url(&arg)),
            url => url,
        })
        .collect()
}

fn file_url(path: &str) -> String {
    let parts: Vec<String> = path.split(['/', '\\']).map(|p| nav::encode(p).replace("%3A", ":")).collect();
    format!("file:///{}", parts.join("/").trim_start_matches('/'))
}

/// Point d'entrée commun à tous les processus (principal, rendu, GPU…).
pub fn run(args: &Args, sandbox_info: *mut u8) -> i32 {
    _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let mut app = Ferrox::new();
    let code = execute_process(Some(args.as_main_args()), Some(&mut app), sandbox_info);
    if code >= 0 {
        return code; // processus auxiliaire terminé
    }

    #[cfg(target_os = "macos")]
    mac::create_app();

    let profile = store::data_dir().join("Chromium");
    let profile = profile.to_string_lossy();
    let settings = Settings {
        root_cache_path: profile.as_ref().into(),
        cache_path: profile.as_ref().into(),
        locale: "fr".into(),
        accept_language_list: "fr-FR,fr,en-US,en".into(),
        persist_session_cookies: 1,
        log_severity: LogSeverity::ERROR,
        log_file: store::data_dir().join("chromium.log").to_string_lossy().as_ref().into(),
        ..Default::default()
    };
    if initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), sandbox_info) == 0 {
        // Ferrox déjà ouvert : l'adresse lui a été transmise.
        return get_exit_code();
    }
    #[cfg(target_os = "macos")]
    let _delegate = mac::finish_app();
    run_message_loop();
    app::drop_app();
    shutdown();
    0
}

/// Windows : appelé par `bootstrap.exe` (renommé `ferrox.exe`), qui prépare le bac à sable.
#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
extern "C" fn RunWinMain(instance: sys::HINSTANCE, _line: *const u8, _show: i32, sandbox_info: *mut u8) -> i32 {
    run(&Args::from(MainArgs { instance }), sandbox_info)
}
