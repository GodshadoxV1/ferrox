//! Fichiers : téléchargements (Ferrox et Prism), imports, sauvegarde, mots de passe, extensions.

use super::{App, Ev, background, emit, json, later, open_path, run};
use crate::{
    archive,
    downloads::{self, DlState, Download},
    ext,
    import::{self, Found, Preview},
    keys,
    prism::{self, Answer, Order},
    scheme::Msg,
    settings,
    store::{Fetched, Store, data_dir, downloads_dir, now},
    vault::{self, Login, Vault},
    view,
};
use cef::{rc::*, *};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

/// Numéros des téléchargements de Prism, hors de portée de ceux de Chromium.
const PRISM_IDS: u32 = 1 << 30;
const MAX_DONE: usize = 1000;

/// Téléchargement proposé à Prism ; Chromium attend la réponse pour commencer le sien.
pub struct Offer {
    pub id: u32,
    pub order: Order,
    pub path: PathBuf,
    pub ask: bool,
    pub start: BeforeDownloadCallback,
}

type Done = Box<dyn FnOnce(String) + Send>;

/// Cookies d'une adresse. CEF ne signale pas la fin de la liste, seulement en lâchant le visiteur.
struct Jar {
    found: Mutex<Vec<String>>,
    done: Mutex<Option<Done>>,
}

impl Drop for Jar {
    fn drop(&mut self) {
        if let Some(done) = self.done.lock().expect("cookies").take() {
            done(self.found.lock().expect("cookies").join("; "));
        }
    }
}

wrap_cookie_visitor! {
    struct Cookies { jar: Arc<Jar> }

    impl CookieVisitor {
        fn visit(&self, cookie: Option<&Cookie>, _count: i32, _total: i32, _delete: Option<&mut i32>) -> i32 {
            if let Some(cookie) = cookie {
                self.jar.found.lock().expect("cookies").push(format!("{}={}", cookie.name, cookie.value));
            }
            1
        }
    }
}

wrap_run_file_dialog_callback! {
    struct Picked { purpose: &'static str }

    impl RunFileDialogCallback {
        fn on_file_dialog_dismissed(&self, file_paths: Option<&mut CefStringList>) {
            let path = file_paths.and_then(|list| std::mem::take(list).into_iter().next());
            if let Some(path) = path {
                emit(Ev::Picked(self.purpose, path.into()));
            }
        }
    }
}

fn slot(
    downloads: &mut [(Download, Option<DownloadItemCallback>)],
    id: u32,
) -> Option<&mut (Download, Option<DownloadItemCallback>)> {
    downloads.iter_mut().find(|(d, _)| d.id == id)
}

impl App {
    pub(super) fn file_message(&mut self, from: u32, msg: &Msg) -> bool {
        let v = msg.v.as_str();
        let config = &mut self.store.config;
        match msg.a.as_str() {
            "dl-stop" => {
                if let Some((item, callback)) = slot(&mut self.downloads, msg.id) {
                    if !item.prism.is_empty() {
                        self.tell_prism("remove", msg.id);
                        self.downloads.retain(|(d, _)| d.id != msg.id);
                    } else if let Some(callback) = callback {
                        callback.cancel();
                    }
                }
                self.render_pages("downloads");
            }
            "dl-pause" => {
                if let Some((item, callback)) = slot(&mut self.downloads, msg.id) {
                    let pause = item.state == DlState::Running;
                    item.state = if pause { DlState::Paused } else { DlState::Running };
                    item.speed = 0;
                    if !item.prism.is_empty() {
                        self.tell_prism(if pause { "pause" } else { "resume" }, msg.id);
                    } else if let Some(callback) = callback {
                        if pause { callback.pause() } else { callback.resume() }
                    }
                }
                self.render_pages("downloads");
            }
            "dl-encore" => {
                if let Some(at) = self.downloads.iter().position(|(d, _)| d.id == msg.id) {
                    let url = self.downloads.remove(at).0.url;
                    self.fetch(&url);
                }
                self.render_pages("downloads");
            }
            "dl-oubli" => {
                self.downloads.retain(|(d, _)| d.id != msg.id);
                self.render_pages("downloads");
            }
            "dl-ouvrir" | "dl-dossier" | "dl-refaire" | "dl-oublier" => {
                let Some(item) = self.store.downloads.get(msg.id as usize).cloned() else { return true };
                match msg.a.as_str() {
                    "dl-refaire" => self.fetch(&item.url),
                    "dl-oublier" => _ = self.store.downloads.remove(msg.id as usize),
                    _ => open_path(&item.path, msg.a == "dl-dossier"),
                }
                self.save_soon();
                self.render_pages("downloads");
            }
            "dl-genre" | "dl-cherche" => {
                if msg.a == "dl-genre" {
                    self.dl_view.0 = v.into()
                } else {
                    self.dl_view.1 = v.into()
                }
                self.patch_tab(from, "dl-finis", &downloads::finished(&self.store.downloads, &self.dl_view));
            }
            "dl-dernier" => {
                self.close_popup();
                if let Some(item) = self.store.downloads.iter().find(|f| f.path.to_string_lossy() == v) {
                    open_path(&item.path, false);
                }
            }
            "dl-vider" => {
                self.store.downloads.clear();
                self.save_soon();
                self.render_pages("downloads");
            }
            "dossier-choix" => self.pick("dossier", FileDialogMode::OPEN_FOLDER, "Dossier des téléchargements", ""),

            "import-ouvrir" => self.pick("import", FileDialogMode::OPEN, "Fichier à importer", ""),
            "import-fichier" => {
                let found = import::parse(v);
                self.examined("Fichier choisi".into(), found);
            }
            "importer" => match import::sources().into_iter().find(|s| s.id == v) {
                Some(source) => {
                    self.import_say("Lecture du profil…");
                    thread::spawn(move || emit(Ev::Examined(source.name.clone(), import::read(&source))));
                }
                None => self.import_say("Profil introuvable."),
            },
            "import-oui" => {
                if let Some(preview) = self.preview.take() {
                    let report = import::apply(&mut self.store, preview);
                    self.vault = None; // relu avec les nouveaux comptes
                    self.has_vault = Vault::exists();
                    if self.tabs.iter().any(|t| t.page() == Some("passwords")) {
                        _ = self.open_vault();
                    }
                    for page in ["bookmarks", "history", "passwords"] {
                        self.render_pages(page);
                    }
                    self.restyle();
                    self.render_settings();
                    self.import_say(&report.join("\n"));
                }
            }
            "import-non" => {
                self.preview = None;
                self.update_settings(&[("apercu-import", String::new())]);
                self.import_say("");
            }

            "sauver-historique" => self.backup.0 = v == "true",
            "sauver-medias" => self.backup.1 = v == "true",
            "sauver" => self.pick("sauver", FileDialogMode::SAVE, "Enregistrer la sauvegarde", "Ferrox-sauvegarde.zip"),
            "restaurer" => self.pick("restaurer", FileDialogMode::OPEN, "Sauvegarde de Ferrox", ""),
            "restaurer-oui" => {
                if let Some(plan) = self.restore.take() {
                    // Plus rien ne doit s'écrire par-dessus les fichiers restaurés.
                    self.save();
                    _ = self.store.flush();
                    self.frozen = true;
                    self.update_settings(&[("retour-sauvegarde", "Restauration en cours…".into())]);
                    let work = move || {
                        archive::restore(&plan)?;
                        // Une sauvegarde peut venir d'ailleurs : ses extensions attendent un accord.
                        let mut store = Store::load(data_dir());
                        store.config.extensions.values_mut().for_each(|on| *on = false);
                        store.config.welcomed = true;
                        store.save().map_err(|e| e.to_string())?;
                        store.flush()
                    };
                    background(work, |app, done| match done {
                        Ok(()) => app.relaunch(),
                        Err(error) => {
                            app.frozen = false;
                            app.update_settings(&[("retour-sauvegarde", view::esc(&error))]);
                        }
                    });
                }
            }
            "copie-retour" => {
                let when = u64::from(msg.id);
                self.save();
                _ = self.store.flush();
                self.frozen = true;
                background(
                    move || archive::copy_back(data_dir(), when, now()),
                    |app, done| match done {
                        Ok(()) => app.relaunch(),
                        Err(error) => {
                            app.frozen = false;
                            app.update_settings(&[("retour-sauvegarde", view::esc(&error))]);
                        }
                    },
                );
            }
            "restaurer-non" => {
                self.restore = None;
                self.update_settings(&[("retour-sauvegarde", String::new())]);
            }

            "mdp-plus" => {
                let mut parts = v.splitn(3, '\n');
                let mut next = || parts.next().unwrap_or_default().to_owned();
                let (site, user, password) = (next(), next(), next());
                let full = if site.contains("://") { site } else { format!("https://{site}") };
                let error = match vault::origin(&full).filter(|s| s.contains('.') || s.contains("localhost")) {
                    None => "Adresse du site non reconnue.".into(),
                    Some(_) if password.is_empty() => "Il manque le mot de passe.".into(),
                    Some(site) => self.change_vault(|v| {
                        _ = v.add(Login { site, user: user.trim().into(), password, ..Login::default() })
                    }),
                };
                self.patch_tab(from, "retour-mdp", &view::esc(&error));
            }
            "mdp-voir" => {
                self.reveal = if self.reveal == msg.id { 0 } else { msg.id };
                self.render_pages("passwords");
            }
            "mdp-copier" => {
                if let Some(password) = self.login(msg.id).map(|l| l.password) {
                    run(self.top.browser.as_ref(), &format!("F.copy({})", json(&password)));
                }
            }
            "mdp-moins" => {
                self.change_vault(|v| v.logins.retain(|l| l.id != msg.id));
            }
            "mdp-importer" => self.page("settings"),
            "remplir" => {
                let url = self.current().map(|t| t.info.url.clone()).unwrap_or_default();
                let found: Vec<Login> = match self.open_vault() {
                    Ok(vault) => vault.matching(&url).into_iter().cloned().collect(),
                    Err(_) => return self.go_passwords(),
                };
                match found.as_slice() {
                    [] => return self.go_passwords(),
                    [one] => self.fill(one.id),
                    _ => {
                        let menu = view::login_menu(&found);
                        self.shown = super::Shown::Logins(menu);
                        let height = found.len().min(12) as i32 * view::ROW_H + 12;
                        self.menu_at = (msg.x - 310, msg.y + 4);
                        self.show_popup(super::Popup::Menu, (msg.x - 310).max(0), msg.y + 4, 310, height);
                    }
                }
            }
            "remplir-compte" => {
                self.close_popup();
                self.fill(msg.id);
            }

            "extension-plus" => self.pick("extension", FileDialogMode::OPEN, "Extension (.zip ou .crx)", ""),
            "extension-dossier" => self.pick("extension", FileDialogMode::OPEN_FOLDER, "Dossier de l’extension", ""),
            "extension-moins" => {
                let error = ext::remove(v).err().unwrap_or_default();
                config.extensions.remove(v);
                self.show_extensions(&error);
            }

            "touche" => {
                self.capture = v.into();
                *crate::handlers::CAPTURE.lock().expect("raccourci") = true;
                self.render_settings();
            }
            "touche-annuler" => self.key(String::new()),
            "touche-sans" => {
                keys::assign(config, v, "");
                self.restyle();
                self.render_settings();
            }
            "touche-origine" => {
                config.keys.remove(v);
                self.restyle();
                self.render_settings();
            }
            other => {
                if let Some(part) = other.strip_prefix("import-choix:") {
                    if let (Some(preview), Some(part)) = (&mut self.preview, import::PARTS.iter().find(|p| p.0 == part))
                    {
                        preview.picked.retain(|p| *p != part.0);
                        if v == "true" {
                            preview.picked.push(part.0);
                        }
                    }
                } else if let Some(dir) = other.strip_prefix("extension:") {
                    if let Some(on) = config.extensions.get_mut(dir) {
                        *on = v == "true";
                    }
                    self.show_extensions("");
                } else {
                    return false;
                }
            }
        }
        true
    }

    /// Cookies, stockage et cache d'un site. Ses onglets ouverts sont rechargés : ils garderaient l'ancien état.
    pub(super) fn clear_site(&mut self, url: &str) {
        let site = crate::shield::site(url).to_owned();
        let context = match self.current().is_some_and(|t| t.info.private) {
            true => self.private.clone(),
            false => request_context_get_global_context(),
        };
        if let Some(cookies) = context.and_then(|c| c.cookie_manager(None)) {
            cookies.visit_all_cookies(Some(&mut crate::handlers::Forget::new(site.clone())));
        }
        if let (Some(host), Some(mut params)) = (self.host(), dictionary_value_create()) {
            let origin = url.split('/').take(3).collect::<Vec<_>>().join("/");
            params.set_string(Some(&"origin".into()), Some(&origin.as_str().into()));
            params.set_string(Some(&"storageTypes".into()), Some(&"all".into()));
            host.execute_dev_tools_method(0, Some(&"Storage.clearDataForOrigin".into()), Some(&mut params));
        }
        self.act("recharger");
        self.say("poubelle", &format!("Données de {site} effacées."), None);
    }

    /// Raccourci tapé, ou rien si l'utilisateur renonce.
    pub(super) fn key(&mut self, combo: String) {
        *crate::handlers::CAPTURE.lock().expect("raccourci") = false;
        let action = std::mem::take(&mut self.capture);
        if !combo.is_empty() && !action.is_empty() {
            keys::assign(&mut self.store.config, &action, &combo);
        }
        self.restyle();
        self.render_settings();
    }

    pub(super) fn pick(&self, purpose: &'static str, mode: FileDialogMode, title: &str, name: &str) {
        if let Some(host) = self.host() {
            let name =
                if name.is_empty() { String::new() } else { downloads_dir().join(name).to_string_lossy().into_owned() };
            host.run_file_dialog(
                mode,
                Some(&crate::langue::tr(title).into()),
                Some(&name.as_str().into()),
                Some(&mut CefStringList::new()), // `None` fait planter CEF, qui lit la liste sans la vérifier
                Some(&mut Picked::new(purpose)),
            );
        }
    }

    pub(super) fn picked(&mut self, purpose: &str, path: PathBuf) {
        match purpose {
            "dossier" => {
                self.store.config.download_dir = path.to_string_lossy().into_owned();
                self.restyle();
                self.render_settings();
            }
            "site" => {
                let site = std::mem::take(&mut self.rule_site);
                self.store.config.rules.entry(site).or_default().folder = path.to_string_lossy().into_owned();
                self.restyle();
                self.render_settings();
            }
            "import" => {
                self.import_say("Lecture du fichier…");
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                thread::spawn(move || {
                    let found = import::open(&path, &|text| emit(Ev::Reading(text)));
                    emit(Ev::Examined(name, found));
                });
            }
            "sauver" => {
                self.save(); // ce qui vient d'être changé doit y être
                if let Err(error) = self.store.flush() {
                    return self.update_settings(&[("retour-sauvegarde", view::esc(&error))]);
                }
                let (history, media) = self.backup;
                self.update_settings(&[("retour-sauvegarde", "Sauvegarde en cours…".into())]);
                let work = move || match archive::backup(&path, history, media) {
                    Ok(size) => format!("Sauvegarde enregistrée : {}, {}.", path.display(), view::size(size as i64)),
                    Err(error) => error,
                };
                background(work, |app, text| app.update_settings(&[("retour-sauvegarde", view::esc(&text))]));
            }
            "restaurer" => {
                self.update_settings(&[("retour-sauvegarde", "Vérification de la sauvegarde…".into())]);
                background(
                    move || archive::check(&path),
                    |app, checked| {
                        let html = match checked {
                            Ok(plan) => {
                                let html = format!(
                                    r#"Cette sauvegarde contient : {}. Elle remplacera vos données actuelles, puis Ferrox redémarrera. <span class="actions"><button class="btn fort" data-a="restaurer-oui">Remplacer</button><button class="btn" data-a="restaurer-non">Annuler</button></span>"#,
                                    view::esc(&plan.summary)
                                );
                                app.restore = Some(plan);
                                html
                            }
                            Err(error) => view::esc(&error),
                        };
                        app.update_settings(&[("retour-sauvegarde", html)]);
                    },
                );
            }
            _ => {
                self.update_settings(&[("retour-extension", "Installation en cours…".into())]);
                background(
                    move || ext::install(&path),
                    |app, installed| {
                        let answer = match installed {
                            Ok(done) => {
                                app.store.config.extensions.insert(done.dir, true);
                                format!("{} est installée.", done.name)
                            }
                            Err(error) => error,
                        };
                        app.show_extensions(&answer);
                    },
                );
            }
        }
    }

    fn show_extensions(&mut self, answer: &str) {
        self.restyle();
        self.render_settings();
        self.update_settings(&[("retour-extension", view::esc(answer))]);
    }

    pub(super) fn import_say(&self, text: &str) {
        let html = view::esc(text).replace('\n', "<br>");
        self.update_settings(&[("retour-import", html)]);
    }

    pub(super) fn examined(&mut self, name: String, found: Result<Found, String>) {
        match found {
            Ok(found) => {
                let preview = Preview::new(name, found);
                self.import_say("");
                self.update_settings(&[("apercu-import", settings::preview(&preview, &self.store))]);
                self.preview = Some(preview);
            }
            Err(error) => self.import_say(&error),
        }
    }

    // ------------------------------------------------------------ mots de passe

    pub(super) fn open_vault(&mut self) -> &mut Result<Vault, String> {
        self.vault.get_or_insert_with(Vault::open)
    }

    fn login(&mut self, id: u32) -> Option<Login> {
        self.open_vault().as_ref().ok()?.logins.iter().find(|l| l.id == id).cloned()
    }

    /// Rend le message d'erreur, vide si tout s'est bien passé.
    fn change_vault(&mut self, change: impl FnOnce(&mut Vault)) -> String {
        let result = match self.open_vault() {
            Ok(vault) => {
                change(vault);
                vault.save()
            }
            Err(error) => Err(error.clone()),
        };
        self.reveal = 0;
        self.has_vault = Vault::exists();
        self.render_pages("passwords");
        result.err().unwrap_or_default()
    }

    fn go_passwords(&mut self) -> bool {
        self.page("passwords");
        true
    }

    /// Remplit le formulaire de l'onglet affiché. L'adresse est relue sur la page elle-même : elle a pu changer.
    fn fill(&mut self, id: u32) {
        let Some(login) = self.login(id) else { return };
        let Some(tab) = self.current() else { return };
        let Some(frame) = tab.browser.as_ref().and_then(ImplBrowser::main_frame) else { return };
        let url = crate::scheme::text(&frame.url());
        let view = tab.view.clone();
        if matches!(self.open_vault(), Ok(vault) if vault.matching(&url).iter().any(|l| l.id == id)) {
            if let Some(view) = view {
                view.request_focus();
            }
            frame.execute_java_script(Some(&vault::fill_script(&login).as_str().into()), None, 0);
        }
    }

    // ------------------------------------------------------------ téléchargements

    /// Télécharge avec Ferrox, sans repasser par Prism.
    fn fetch(&mut self, url: &str) {
        crate::handlers::DIRECT.lock().expect("téléchargements").insert(url.into());
        if let Some(host) = self.host() {
            host.start_download(Some(&url.into()));
        }
    }

    pub(super) fn download(&mut self, tab: u32, mut item: Download, callback: Option<DownloadItemCallback>) {
        if self.handed.contains(&item.id) {
            return; // annulé chez Chromium parce que Prism l'a pris
        }
        let known = self.downloads.iter().position(|(d, _)| d.id == item.id);
        // L'onglet peut avoir disparu depuis : ce qui a été vu au début reste vrai.
        item.private = match known {
            Some(at) => self.downloads[at].0.private,
            None => self.tab(tab).is_some_and(|t| t.info.private),
        };
        if known.is_none() && item.path.as_os_str().is_empty() {
            return;
        }
        let over = !item.active();
        if over && !item.private {
            if let Some(at) = known {
                self.downloads.remove(at);
            }
            // Annulé avant d'avoir commencé : rien à raconter.
            if known.is_some() || item.state == DlState::Done {
                self.fetched(&item);
            }
        } else if let Some(at) = known {
            let paused = self.downloads[at].0.state == DlState::Paused && item.state == DlState::Running;
            self.downloads[at] = (item, callback);
            if paused {
                self.downloads[at].0.state = DlState::Paused; // dernière mesure avant la pause
            }
        } else {
            self.downloads.push((item, callback));
        }
        self.patch_downloads(over || known.is_none());
    }

    /// Une mesure de vitesse ne redessine que la partie en cours : la liste des fichiers finis interroge le disque.
    fn patch_downloads(&mut self, everything: bool) {
        self.live.downloads = self
            .downloads
            .iter()
            .filter(|(d, _)| d.active() && !d.private)
            .map(|(d, _)| {
                (d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), d.percent())
            })
            .collect();
        if self.store.config.widgets.iter().any(|w| w.kind == "fichiers" && !w.off) {
            self.render_pages("newtab");
        }
        if everything {
            return self.render_pages("downloads");
        }
        let html = downloads::running(&self.downloads.iter().map(|d| d.0.clone()).collect::<Vec<_>>());
        for tab in self.tabs.iter().filter(|t| t.page() == Some("downloads")) {
            self.patch_tab(tab.info.id, "dl-cours", &html);
        }
    }

    fn fetched(&mut self, item: &Download) {
        let failed = item.state == DlState::Failed;
        let list = &mut self.store.downloads;
        list.retain(|f| f.path != item.path || f.failed != failed && !failed);
        list.push(Fetched {
            url: item.url.clone(),
            path: item.path.clone(),
            size: item.received.max(item.total),
            when: now(),
            failed,
            error: item.error.clone(),
        });
        if list.len() > MAX_DONE {
            list.remove(0);
        }
        self.fresh = true;
        self.save_soon();
        if item.error != "Annulé"
            && !self.tabs.iter().any(|t| t.info.id == self.active && t.page() == Some("downloads"))
        {
            let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if failed {
                self.say("info", &format!("{name} : {}", item.error), Some(("page:downloads", "", "Voir")));
            } else {
                let path = format!(r#"data-v="{}""#, view::esc(&item.path.to_string_lossy()));
                self.say("down", &format!("{name} est téléchargé."), Some(("dl-dernier", &path, "Ouvrir")));
            }
        }
    }

    pub(super) fn offer(&mut self, tab: u32, offer: Offer) {
        // Prism garde une liste des téléchargements : un onglet privé n'y a pas sa place.
        let private = self.tab(tab).is_none_or(|t| t.info.private);
        let manager = cookie_manager_get_global_manager(None).filter(|_| !private);
        let Some(manager) = manager else { return self.start_own(offer) };
        let (id, mut order) = (offer.id, offer.order.clone());
        let ask = move |cookies: String| {
            order.cookies = cookies;
            thread::spawn(move || emit(Ev::Handed(id, prism::find().and_then(|p| p.hand_over(&order)))));
        };
        let jar = Arc::new(Jar { found: Mutex::default(), done: Mutex::new(Some(Box::new(ask))) });
        let url = offer.order.final_url.clone();
        self.offers.push(offer);
        manager.visit_url_cookies(Some(&url.as_str().into()), 1, Some(&mut Cookies::new(jar)));
    }

    fn start_own(&self, offer: Offer) {
        offer.start.cont(Some(&offer.path.to_string_lossy().as_ref().into()), offer.ask.into());
    }

    pub(super) fn handed(&mut self, id: u32, answer: Option<Answer>) {
        let Some(at) = self.offers.iter().position(|o| o.id == id) else { return };
        let offer = self.offers.remove(at);
        match answer {
            Some(Answer::Taken(number)) => {
                self.handed.insert(id);
                if let Some(callback) = self.held.remove(&id) {
                    callback.cancel();
                }
                if number.is_empty() {
                    self.notice = format!("Prism a pris « {} ».", offer.order.name);
                } else {
                    let item = Download {
                        id: PRISM_IDS + self.handed.len() as u32,
                        prism: number,
                        url: offer.order.url,
                        path: PathBuf::from(offer.order.name),
                        total: offer.order.size,
                        ..Download::default()
                    };
                    self.downloads.push((item, None));
                    self.poll_prism();
                }
            }
            left => {
                self.notice = match left {
                    Some(Answer::Left(why)) => format!("Dernier fichier gardé par Ferrox : {why}."),
                    _ => "Prism n’a pas répondu : Ferrox a téléchargé lui-même.".into(),
                };
                self.held.remove(&id);
                self.start_own(offer);
            }
        }
        self.render_pages("downloads");
    }

    fn tell_prism(&self, what: &'static str, id: u32) {
        if let Some((item, _)) = self.downloads.iter().find(|(d, _)| d.id == id) {
            let number = item.prism.clone();
            thread::spawn(move || prism::find().map(|p| p.order(what, &number)));
        }
    }

    pub(super) fn poll_prism(&self) {
        let ids: Vec<String> = self
            .downloads
            .iter()
            .filter(|(d, _)| !d.prism.is_empty() && d.active())
            .map(|(d, _)| d.prism.clone())
            .collect();
        if !ids.is_empty() {
            thread::spawn(move || {
                let state = prism::find().and_then(|p| if p.follows() { p.state(&ids) } else { None });
                emit(Ev::Prism(state));
            });
        }
    }

    pub(super) fn prism_state(&mut self, state: Option<Vec<Download>>) {
        let Some(list) = state else {
            let before = self.downloads.len();
            self.downloads.retain(|(d, _)| d.prism.is_empty());
            if self.downloads.len() != before {
                self.notice = "Prism s’occupe du téléchargement. Pour le suivre ici, autorisez-le dans Prism : Réglages, « MCP & CLI ».".into();
            }
            return self.render_pages("downloads");
        };
        let mut done = Vec::new();
        self.downloads.retain_mut(|(item, _)| {
            if item.prism.is_empty() || !item.active() {
                return true;
            }
            let Some(new) = list.iter().find(|d| d.prism == item.prism) else { return false }; // retiré dans Prism
            let (id, url) = (item.id, item.url.clone());
            *item = Download { id, url, ..new.clone() };
            if item.state == DlState::Done {
                done.push(item.clone());
            }
            item.state != DlState::Done
        });
        for item in &done {
            self.fetched(item);
        }
        if self.downloads.iter().any(|(d, _)| !d.prism.is_empty() && d.active()) {
            later(Ev::PrismPoll, 1000);
        }
        self.render_pages("downloads");
    }

    pub(super) fn downloads_page(&self) -> String {
        let list: Vec<Download> = self.downloads.iter().map(|d| d.0.clone()).collect();
        downloads::page(&list, &self.store.downloads, &self.notice, &self.dl_view)
    }

    /// La page est encore là, mais plus rien n'y est neuf.
    pub(super) fn seen(&mut self) {
        self.fresh = false;
    }
}
