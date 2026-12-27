//! Page Nouvel onglet : widgets, fonds d'écran, ambiances, minuteurs, météo.

use super::{App, Band, Ev, NEWTAB, Tab, emit, json, later, run_in_tab};
use crate::{
    ambiance, diag,
    downloads::Download,
    focus::Phase,
    homes,
    meteo::{self, Weather},
    nav, net,
    rss::{self, Feed},
    scheme::{self, Msg},
    shield,
    store::{Mix, Sound, Wall, free_id, now},
    view::{self, TabInfo},
    widgets::{self, Layout, Widget},
};
use cef::*;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Fin de la séance de travail en cours (secondes Unix), lue par le filtre des adresses ; 0 sans séance.
pub static WORK_END: AtomicU64 = AtomicU64::new(0);
const WEATHER_AGE: u64 = 30 * 60;
const UNDO: usize = 20;

impl App {
    /// Rend vrai si le message était pour cette partie.
    pub(super) fn home_message(&mut self, from: u32, msg: &Msg) -> bool {
        let v = msg.v.as_str();
        match msg.a.as_str() {
            "page-choix" => self.show_home(msg.id),
            "page-plus" => {
                self.undo.clear();
                if homes::create(&mut self.store.config, v) {
                    self.home_changed(true);
                    self.ask_weather();
                }
            }
            "page-moins" => {
                self.undo.clear();
                homes::remove(&mut self.store.config, msg.id);
                self.home_changed(true);
            }
            "widget-place" => {
                let at: Vec<i32> = v.split(' ').filter_map(|n| n.parse().ok()).collect();
                if let [x, y, w, h] = at[..] {
                    self.change_widgets(|list| {
                        if let Some(widget) = list.iter_mut().find(|w| w.id == msg.id) {
                            widget.place(x, y, w, h);
                        }
                    });
                }
            }
            "widget-plus" => {
                self.remember();
                widgets::add(&mut self.store.config, v);
                homes::renumber(&mut self.store.config);
                self.home_changed(true);
            }
            "widget-double" => self.change_widgets(|list| {
                if let Some(mut copy) = list.iter().find(|w| w.id == msg.id).cloned() {
                    copy.id = list.iter().map(|w| w.id).max().unwrap_or(0) + 1;
                    let (x, y, w, h) = (copy.x + 1, copy.y + 1, copy.w, copy.h);
                    copy.place(x, y, w, h);
                    list.push(copy);
                }
            }),
            "widget-moins" => {
                self.change_widgets(|list| list.retain(|w| w.id != msg.id));
                self.store.focus.stop(msg.id);
                self.follow_focus();
            }
            "widgets-defaire" => {
                if let Some(old) = self.undo.pop() {
                    self.store.config.widgets = old;
                    self.home_changed(true);
                }
            }
            "disposition" => self.change_widgets(|list| *list = widgets::preset(v)),
            "disposition-perso" => {
                if let Some(layout) = self.store.config.layouts.get(msg.id as usize).cloned() {
                    self.change_widgets(|list| *list = layout.widgets);
                }
            }
            "disposition-plus" => {
                let name: String = v.trim().chars().take(40).collect();
                if !name.is_empty() {
                    let config = &mut self.store.config;
                    config.layouts.retain(|l| l.name != name);
                    config.layouts.push(Layout { name, widgets: config.widgets.clone() });
                    self.home_changed(true);
                }
            }
            "disposition-moins" => {
                if (msg.id as usize) < self.store.config.layouts.len() {
                    self.store.config.layouts.remove(msg.id as usize);
                    self.home_changed(true);
                }
            }
            "meteo" | "flux" => {
                self.asked.clear();
                self.live.weather.retain(|_, w| w.error.is_none());
                self.home_changed(false);
                self.ask_weather();
            }
            "notes" => {
                self.store.focus.notes = v.chars().take(20_000).collect();
                self.share_notes(true);
                self.save_soon();
            }
            "tache" | "tache-plus" => {
                if msg.k == "entree" {
                    self.store.focus.add_task(v);
                    self.home_changed(false);
                    self.run_in(from, "F.vider('tache')");
                }
            }
            "tache-faite" => {
                self.store.focus.check_task(msg.id);
                self.home_changed(false);
            }
            "tache-moins" => {
                self.store.focus.tasks.retain(|t| t.id != msg.id);
                self.home_changed(false);
            }
            "date-plus" => {
                // Le champ de date n'a pas de saut de ligne : la première ligne est la date.
                let (day, text) = v.split_once('\n').unwrap_or((v, ""));
                self.store.focus.add_event(day, text);
                self.home_changed(false);
            }
            "date-moins" => {
                self.store.focus.events.retain(|e| e.id != msg.id);
                self.home_changed(false);
            }
            "tache-choix" => {
                let focus = &mut self.store.focus;
                focus.task = if focus.task == msg.id { 0 } else { msg.id };
                self.home_changed(false);
            }
            "taches-menage" => {
                self.store.focus.tasks.retain(|t| t.done == 0);
                self.home_changed(false);
            }
            "minuteur-go" | "minuteur-repos" => {
                if let Some(widget) = homes::widget(&self.store.config, msg.id).cloned() {
                    let phase = match (widget.kind.as_str(), msg.a.as_str()) {
                        ("minuteur", _) => Phase::Minuteur,
                        (_, "minuteur-go") => Phase::Travail,
                        _ => Phase::Pause,
                    };
                    self.start_timer(&widget, phase);
                }
            }
            "minuteur-pause" => {
                self.store.focus.toggle(msg.id);
                self.follow_focus();
            }
            "minuteur-stop" => {
                self.store.focus.stop(msg.id);
                self.follow_focus();
            }
            "concentration-pause" => {
                self.focus_pause = now() + 300;
                self.follow_focus();
                if let Some(url) = self.tab(from).and_then(|t| t.shut.take()) {
                    self.go(from, &url);
                }
            }
            "son" => {
                let on = !self.store.config.sounds.contains_key(v);
                ambiance::set(&mut self.store.config, v, if on { 60 } else { 0 });
                self.live.playing = !self.store.config.sounds.is_empty() && (on || self.live.playing);
                self.play(false);
                self.home_changed(false);
            }
            "son-general" => {
                self.store.config.sound_volume = v.parse().unwrap_or(70).min(100);
                self.play(false);
                self.save_soon();
            }
            "son-arret" => {
                let minutes = v.parse::<u64>().unwrap_or(0).min(600);
                self.live.sound_end = if minutes == 0 { 0 } else { now() + minutes * 60 };
                if minutes > 0 {
                    later(Ev::Quiet, minutes * 60_000);
                }
                self.home_changed(false);
            }
            "son-ajout" => {
                let id = free_id(self.store.config.sound_files.iter().map(|f| f.id.as_str()));
                match scheme::adopt_sound(&id) {
                    Ok(()) => {
                        let name = title(&msg.k, "Mon son");
                        self.store.config.sound_files.push(Sound { id: id.clone(), name });
                        ambiance::set(&mut self.store.config, &id, 60);
                        self.live.playing = true;
                        self.play(false);
                        self.home_changed(false);
                    }
                    Err(error) => self.run_in(from, &format!("alert({})", json(&error))),
                }
            }
            "son-moins" => {
                self.store.config.sounds.remove(v);
                self.store.config.sound_files.retain(|f| f.id != v);
                if let Some(path) = scheme::library("son", v) {
                    _ = std::fs::remove_file(path);
                }
                self.play(false);
                self.home_changed(false);
            }
            "melange" => {
                let own = self.store.config.mixes.iter().find(|m| m.name == v).map(|m| m.sounds.clone());
                let given = ambiance::MIXES.iter().find(|m| m.0 == v);
                let given = given.map(|m| m.1.iter().map(|(id, n)| ((*id).to_owned(), *n)).collect());
                if let Some(sounds) = own.or(given) {
                    self.store.config.sounds = sounds;
                    self.live.playing = true;
                    self.play(false);
                    self.home_changed(false);
                }
            }
            "melange-plus" => {
                let name: String = v.trim().chars().take(40).collect();
                let config = &mut self.store.config;
                if msg.k == "entree" && !name.is_empty() && !config.sounds.is_empty() {
                    config.mixes.retain(|m| m.name != name);
                    config.mixes.push(Mix { name, sounds: config.sounds.clone() });
                    self.home_changed(false);
                    self.run_in(from, "F.vider('melange-nom')");
                }
            }
            "melange-moins" => {
                self.store.config.mixes.retain(|m| m.name != v);
                self.home_changed(false);
            }
            "fond" => {
                let config = &mut self.store.config;
                let id = free_id(config.walls.iter().map(|w| w.id.as_str()));
                match scheme::adopt_wallpaper(&id, v == "film") {
                    Ok(video) => {
                        config.wallpaper = true;
                        config.put_wall(&id);
                        config.walls.push(Wall { id, name: title(&msg.k, "Mon fond"), video, ..Wall::default() });
                        self.home_changed(true);
                    }
                    Err(error) => self.update_settings(&[("retour-fond", view::esc(&error))]),
                }
            }
            "fond-choix" => {
                self.store.config.wallpaper = true;
                self.store.config.put_wall(v);
                self.home_changed(true);
            }
            "fond-coeur" | "fond-album" => {
                let id = if msg.a == "fond-coeur" { v.to_owned() } else { self.store.config.wall.clone() };
                if let Some(wall) = self.store.config.walls.iter_mut().find(|w| w.id == id) {
                    if msg.a == "fond-coeur" {
                        wall.favorite = !wall.favorite;
                    } else {
                        wall.album = v.trim().chars().take(30).collect();
                    }
                }
                self.home_changed(true);
            }
            "fond-moins" => {
                let config = &mut self.store.config;
                if config.wall == v {
                    config.wall = config.walls.iter().find(|w| w.id != v).map(|w| w.id.clone()).unwrap_or_default();
                }
                config.walls.retain(|w| w.id != v);
                for path in [scheme::library("fond", v), scheme::library("mini", v)].into_iter().flatten() {
                    _ = std::fs::remove_file(path);
                }
                self.home_changed(true);
            }
            other => {
                if let Some(id) = other.strip_prefix("son:") {
                    ambiance::set(&mut self.store.config, id, v.parse().unwrap_or(0));
                    self.live.playing |= !self.store.config.sounds.is_empty() && v != "0";
                    self.play(false);
                    self.home_changed(false);
                } else if let Some((id, key)) = other.strip_prefix("page:").and_then(|r| r.split_once(':')) {
                    let id = id.parse().unwrap_or(0);
                    let Some(home) = self.store.config.homes.iter_mut().find(|h| h.id == id) else { return true };
                    match key {
                        "nom" => home.name = v.trim().chars().take(30).collect(),
                        "theme" => home.theme = v.into(),
                        "debut" => home.from = v.parse().unwrap_or(0).min(23),
                        "fin" => home.to = v.parse().unwrap_or(0).min(23),
                        _ => {}
                    }
                    self.home_changed(true);
                } else if let Some(id) = other.strip_prefix("widget-visible:") {
                    let id = id.parse().unwrap_or(0);
                    self.change_widgets(|list| {
                        list.iter_mut().filter(|w| w.id == id).for_each(|w| w.off = v != "true");
                    });
                } else if let Some((id, key)) = other.strip_prefix("widget:").and_then(|r| r.split_once(':')) {
                    let id = id.parse().unwrap_or(0);
                    if let Some(widget) = self.store.config.widgets.iter_mut().find(|w| w.id == id) {
                        widget.set(key, v);
                    }
                    self.home_changed(false);
                    if matches!(key, "ville" | "adresse") {
                        self.ask_weather();
                    }
                } else {
                    return false;
                }
            }
        }
        true
    }

    fn run_in(&self, id: u32, script: &str) {
        if let Some(tab) = self.tabs.iter().find(|t| t.info.id == id) {
            run_in_tab(tab, script);
        }
    }

    pub(super) fn remember(&mut self) {
        self.undo.push(self.store.config.widgets.clone());
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
    }

    fn change_widgets(&mut self, change: impl FnOnce(&mut Vec<Widget>)) {
        self.remember();
        change(&mut self.store.config.widgets);
        homes::renumber(&mut self.store.config);
        self.home_changed(true);
        self.ask_weather();
    }

    pub(super) fn show_home(&mut self, id: u32) {
        if homes::show(&mut self.store.config, id) {
            self.undo.clear();
            self.home_changed(true);
            self.ask_weather();
        }
    }

    /// Heure locale, donnée par l'interface ; rien tant qu'elle n'a pas parlé.
    fn hour(&self) -> Option<u32> {
        self.clock.0.map(|shift| (now() as i64 + shift * 60).div_euclid(3600).rem_euclid(24) as u32)
    }

    /// Pages à heure fixe. Agit au changement d'heure seulement : un choix fait à la main tient jusque-là.
    pub(super) fn turn_home(&mut self) {
        let Some(hour) = self.hour() else { return };
        let before = self.clock.1.replace(hour);
        if before == Some(hour) {
            return;
        }
        let config = &self.store.config;
        if let Some(id) = homes::due(config, hour, before.is_none()).or_else(|| homes::over(config, hour)) {
            self.show_home(id);
        }
    }

    /// `structure` : redessiner aussi les réglages, qui listent les widgets et les fonds.
    pub(super) fn home_changed(&mut self, structure: bool) {
        self.restyle();
        self.pulse();
        if structure {
            self.render_settings();
        }
    }

    pub(super) fn next_wall(&mut self) {
        if let Some(id) = self.store.config.next_wall() {
            self.store.config.put_wall(&id);
            self.wall_turned = now();
            self.home_changed(true);
        }
    }

    /// Appelé chaque minute.
    pub(super) fn turn_wall(&mut self) {
        if self.store.config.wall_every == "moments" && self.store.config.wallpaper {
            if let Some(id) = self.hour().and_then(|hour| self.store.config.moment_wall(hour)) {
                self.store.config.put_wall(&id);
                self.home_changed(true);
            }
            return;
        }
        let every = self.store.config.wall_every.parse::<u64>().unwrap_or(0) * 60;
        if every > 0 && self.store.config.wallpaper && now() >= self.wall_turned + every {
            self.next_wall();
        }
    }

    // ------------------------------------------------------------ météo

    pub(super) fn ask_weather(&mut self) {
        let shown = self.tabs.iter().any(|t| t.page() == Some("newtab") && !t.info.private);
        if !shown {
            return;
        }
        self.ask_feeds();
        let visible = self.store.config.widgets.iter().filter(|w| w.kind == "meteo" && !w.off);
        let cities: Vec<String> = visible.map(|w| w.get("ville").to_owned()).filter(|c| !c.is_empty()).collect();
        for city in cities {
            if self.asked.get(&city).is_none_or(|at| now() > at + WEATHER_AGE) {
                self.asked.insert(city.clone(), now());
                let url = meteo::city_url(&city);
                self.requests.extend(net::get(&url, move |body| emit(Ev::City(city, body))));
            }
        }
    }

    fn ask_feeds(&mut self) {
        let visible = self.store.config.widgets.iter().filter(|w| w.kind == "flux" && !w.off);
        let urls: Vec<String> = visible.map(|w| w.get("adresse").trim().to_owned()).filter(|u| !u.is_empty()).collect();
        for url in urls {
            if self.asked.get(&url).is_some_and(|at| now() <= at + WEATHER_AGE) {
                continue;
            }
            self.asked.insert(url.clone(), now());
            let target = if url.contains("://") { url.clone() } else { format!("https://{url}") };
            if !(target.starts_with("https://") || target.starts_with("http://")) {
                let error = "Seules les adresses http et https sont acceptées.".into();
                self.live.feeds.insert(url, Feed { error, ..Feed::default() });
                self.render_pages("newtab");
                continue;
            }
            self.requests.extend(net::get(&target, move |body| {
                let feed = rss::parse(&body);
                emit(Ev::Done(Box::new(move |app| {
                    app.live.feeds.insert(url, feed);
                    app.requests.retain(|r| r.request_status() == UrlrequestStatus::IO_PENDING);
                    app.render_pages("newtab");
                })));
            }));
        }
    }

    // ------------------------------------------------------------ mesures

    /// Un widget de cette sorte est visible sur la page affichée.
    fn shows(&self, kind: &str) -> bool {
        self.store.config.widgets.iter().any(|w| w.kind == kind && !w.off)
    }

    /// Mesure toutes les 3 s, tant que l'onglet affiché en montre le résultat.
    pub(super) fn pulse(&mut self) {
        let wanted = match self.current().and_then(|t| t.page()) {
            Some("tableau") => true,
            Some("newtab") => self.shows("systeme"),
            _ => false,
        };
        if !wanted {
            self.manager = None;
        } else if !self.pulsing {
            self.pulsing = true;
            self.measure();
            later(Ev::Pulse, 3_000);
        }
    }

    pub(super) fn measure(&mut self) {
        let tabs: Vec<(i32, u32)> = self
            .tabs
            .iter()
            .chain(&self.docked)
            .filter_map(|t| t.browser.as_ref().map(|b| (b.identifier(), t.info.id)))
            .collect();
        if self.manager.is_none() {
            self.manager = task_manager_get();
        }
        self.processes = self.manager.as_ref().map(|m| diag::read(m, &tabs)).unwrap_or_default();
        self.live.system = (diag::memory(&self.processes) > 0).then(|| {
            let awake = self.tabs.iter().filter(|t| !t.info.asleep).count();
            (diag::memory(&self.processes), diag::cpu(&self.processes), self.processes.len(), awake, self.tabs.len())
        });
        self.render_pages("tableau");
        if self.shows("systeme") {
            self.render_pages("newtab");
        }
    }

    pub(super) fn dashboard(&self) -> String {
        let tabs: Vec<&TabInfo> = self.tabs.iter().map(|t| &t.info).collect();
        let downloads: Vec<Download> = self.downloads.iter().map(|d| d.0.clone()).collect();
        diag::page(
            &self.store,
            &diag::Facts {
                processes: &self.processes,
                tabs: &tabs,
                downloads: &downloads,
                cache: self.cache,
                blocked: shield::BLOCKED.load(Relaxed),
                day: self.live.day,
            },
        )
    }

    /// Jour local, compté depuis 1970.
    pub(super) fn today(&self) -> u32 {
        (now() as i64 + self.clock.0.unwrap_or(0) * 60).div_euclid(86_400) as u32
    }

    /// Appelé chaque minute : compte la minute au site affiché, si quelqu'un le regarde.
    /// shortcut: précis à la minute près ; mesurer chaque changement d'onglet si cela ne suffit plus.
    pub(super) fn spend(&mut self) {
        self.live.day = self.today();
        let wanted = homes::all_widgets(&self.store.config).any(|w| w.kind == "temps" && !w.off);
        let watched = self.window.as_ref().is_some_and(|w| w.is_active() != 0);
        let Some(tab) = self.current().filter(|t| wanted && watched && !t.info.private) else { return };
        if !tab.info.url.starts_with("http") {
            return;
        }
        let site = nav::host(&tab.info.url).trim_start_matches("www.").to_owned();
        self.store.spend(self.live.day, &site);
        self.save_soon();
    }

    pub(super) fn city(&mut self, city: String, body: &[u8]) {
        match meteo::found(body) {
            Ok((place, url)) => {
                self.requests.extend(net::get(&url, move |body| {
                    let weather = meteo::parse(&place, &body);
                    emit(Ev::Weather(city, weather));
                }));
            }
            Err(error) => {
                let error = if body.is_empty() { "Pas de réponse du service météo.".into() } else { error };
                self.weather(city, Weather { error: Some(error), ..Weather::default() });
            }
        }
    }

    pub(super) fn weather(&mut self, city: String, weather: Weather) {
        self.live.weather.insert(city, weather);
        self.requests.retain(|r| r.request_status() == UrlrequestStatus::IO_PENDING);
        self.render_pages("newtab");
    }

    // ------------------------------------------------------------ ambiances

    /// Envoie l'état au lecteur. Le geste vient d'une autre vue : il faut le transmettre, sans quoi
    /// Chromium garde le son coupé.
    pub(super) fn play(&self, fade: bool) {
        self.sound(&format!("F.ambiance({})", ambiance::state(&self.store.config, self.live.playing, fade)));
    }

    fn sound(&self, script: &str) {
        let Some(host) = self.top.browser.as_ref().and_then(ImplBrowser::host) else { return };
        if let Some(mut params) = dictionary_value_create() {
            params.set_string(Some(&"expression".into()), Some(&script.into()));
            params.set_bool(Some(&"userGesture".into()), 1);
            host.execute_dev_tools_method(0, Some(&"Runtime.evaluate".into()), Some(&mut params));
        }
    }

    pub(super) fn toggle_sound(&mut self) {
        if self.store.config.sounds.is_empty() {
            ambiance::set(&mut self.store.config, "pluie", 60);
        }
        self.live.playing = !self.live.playing;
        self.play(false);
        self.home_changed(false);
    }

    /// La minuterie a pu être repoussée depuis : seule la dernière heure choisie compte.
    pub(super) fn quiet(&mut self) {
        if self.live.sound_end != 0 && now() + 1 >= self.live.sound_end {
            self.live.sound_end = 0;
            if std::mem::take(&mut self.live.playing) {
                self.play(true);
            }
            self.home_changed(false);
        }
    }

    // ------------------------------------------------------------ minuteurs et concentration

    fn start_timer(&mut self, widget: &Widget, phase: Phase) {
        self.focus_pause = 0;
        self.store.focus.start(widget, phase);
        self.bands.retain(|b| !matches!(b, Band::Phase(id, ..) if *id == widget.id));
        self.follow_focus();
    }

    /// Bouton de la barre d'outils : lance ou arrête une séance, en ajoutant le widget s'il manque.
    pub(super) fn toggle_work(&mut self) {
        let find = |list: &[Widget]| list.iter().find(|w| w.kind == "pomodoro").cloned();
        if find(&self.store.config.widgets).is_none() {
            self.remember();
            widgets::add(&mut self.store.config, "pomodoro");
            homes::renumber(&mut self.store.config);
        }
        let Some(widget) = find(&self.store.config.widgets) else { return };
        if self.store.focus.timer(widget.id).is_some() {
            self.store.focus.stop(widget.id);
            self.follow_focus();
        } else {
            self.start_timer(&widget, Phase::Travail);
        }
    }

    /// Après tout changement de minuteur : affichage, filtre des sites, et prochaine échéance.
    pub(super) fn follow_focus(&mut self) {
        let focus = &self.store.focus;
        let end = focus.timers.iter().filter(|t| t.phase == Phase::Travail).map(|t| t.end).max().unwrap_or(0);
        let blocked = self.store.config.focus_block && now() >= self.focus_pause;
        WORK_END.store(if blocked { end } else { 0 }, Relaxed);
        if let Some(left) = focus.next() {
            later(Ev::Timer, left * 1000 + 200);
        }
        if self.focus_pause > now() {
            later(Ev::Timer, (self.focus_pause - now()) * 1000 + 200);
        }
        self.home_changed(false);
    }

    pub(super) fn timer(&mut self) {
        let config = self.store.config.clone();
        let find = |id: u32| homes::widget(&config, id);
        let over = self.store.focus.finish(|id| find(id).map_or(4, |w| w.number("cycle")));
        for (id, phase, next) in &over {
            self.sound("F.carillon()");
            match (next, find(*id)) {
                (Some(next), Some(widget)) if widget.get("suite") == "oui" => self.store.focus.start(widget, *next),
                (next, _) => self.bands.push_back(Band::Phase(*id, *phase, *next)),
            }
        }
        self.follow_focus();
    }

    pub(super) fn start_phase(&mut self, widget: u32, phase: Phase) {
        if let Some(widget) = homes::widget(&self.store.config, widget).cloned() {
            self.start_timer(&widget, phase);
        }
    }

    /// Adresse fermée pendant une séance.
    pub(super) fn shut(&mut self, id: u32, url: String) {
        let Some(tab) = self.tab(id) else { return };
        tab.shut = Some(url);
        if let Some(frame) = tab.browser.as_ref().and_then(ImplBrowser::main_frame) {
            frame.load_url(Some(&"ferrox://focus/".into()));
        }
    }

    pub(super) fn focus_page(&self, tab: &Tab) -> String {
        let end = WORK_END.load(Relaxed);
        view::focus_page(tab.shut.as_deref().unwrap_or(NEWTAB), end.saturating_sub(now()))
    }
}

/// Site fermé en ce moment par une séance de travail.
pub fn closed_now(url: &str, list: &str) -> bool {
    WORK_END.load(Relaxed) > now() && shield::listed(url, list)
}

/// Nom d'un fichier importé, sans son extension.
fn title(file: &str, fallback: &str) -> String {
    let name = file.rsplit_once('.').map_or(file, |p| p.0).trim();
    if name.is_empty() { fallback.into() } else { name.chars().take(60).collect() }
}
