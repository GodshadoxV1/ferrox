//! Onglets : épingles, groupes, espaces de travail, et leurs menus.

use super::{App, Popup, Shown, Tab, TabInfo};
use crate::{
    ext, profiles,
    scheme::Msg,
    store::{Group, SavedTab, Space, base_dir},
    view::{self, Menu},
};
use cef::*;

impl App {
    pub(super) fn tab_message(&mut self, browser: i32, msg: &Msg) -> bool {
        let id = msg.id;
        match msg.a.as_str() {
            "menu" | "menu-espaces" | "menu-site" | "menu-profils" | "menu-panneaux" | "menu-extensions"
            | "menu-lecteurs" | "menu-onglet" | "menu-groupe" => {
                let shown = match msg.a.as_str() {
                    "menu" => Shown::Main,
                    "menu-espaces" => Shown::Spaces,
                    "menu-onglet" => Shown::Tab(id),
                    "menu-lecteurs" => Shown::Media,
                    "menu-extensions" => Shown::Extensions,
                    "menu-panneaux" => Shown::Panels,
                    "menu-profils" => Shown::Profiles,
                    "menu-site" => {
                        self.tally();
                        Shown::Site
                    }
                    _ => Shown::Group(id),
                };
                let from_menu = self.pop.browser.as_ref().is_some_and(|b| b.identifier() == browser);
                if self.popup == Popup::Menu && self.shown == shown {
                    self.close_popup();
                    return true;
                }
                self.shown = shown;
                if self.shown == Shown::Media {
                    self.find_players();
                }
                let menu = self.menu();
                let width = 310;
                let below = self.side.browser.as_ref().is_some_and(|b| b.identifier() == browser);
                let (x, y) = match (from_menu, &self.shown) {
                    (true, _) => self.menu_at, // sous-menu : à la place du menu ouvert
                    (_, Shown::Site) => (msg.x - 60, msg.y + 4),
                    (_, Shown::Main | Shown::Panels | Shown::Extensions | Shown::Media) => (msg.x - width, msg.y + 4),
                    // Les coordonnées viennent d'une vue posée sous la barre du haut.
                    _ => {
                        (msg.x, msg.y + if below { super::TOP_H.load(std::sync::atomic::Ordering::Relaxed) } else { 0 })
                    }
                };
                self.menu_at = (x, y);
                self.show_popup(Popup::Menu, x.max(0), y, width, menu.height);
            }
            "menu-touche" => {
                self.close_popup();
                self.focus_page_view();
            }
            "deplacer" => {
                let place = |id: u32| self.tabs.iter().position(|t| t.info.id == id);
                if let (Some(a), Some(b)) = (place(id), msg.v.parse().ok().and_then(place)) {
                    // Déposé sur un onglet, il rejoint son groupe et prend son épingle.
                    let (group, pinned) = (self.tabs[b].info.group, self.tabs[b].info.pinned);
                    let mut tab = self.tabs.remove(a);
                    (tab.info.group, tab.info.pinned) = (group, pinned);
                    self.tabs.insert(b, tab);
                    self.arrange();
                }
            }
            "onglet-epingle" => self.change_tab(id, |t| {
                t.info.pinned = !t.info.pinned;
                t.info.group = 0;
            }),
            "onglet-bref" => self.change_tab(id, |t| t.info.brief = !t.info.brief),
            "onglet-double" => self.duplicate(id),
            "onglet-muet" => self.change_tab(id, |t| {
                t.info.muted = !t.info.muted;
                if let Some(host) = t.browser.as_ref().and_then(ImplBrowser::host) {
                    host.set_audio_muted(t.info.muted.into());
                }
            }),
            "onglet-veille" => {
                if id == self.active {
                    let next = self.visible().find(|t| t.info.id != id).map(|t| t.info.id);
                    let Some(next) = next else { return self.done_menu() };
                    self.activate(next);
                }
                self.sleep(id);
                self.done_menu();
            }
            "onglet-groupe" => {
                let group = msg.v.parse().unwrap_or(0);
                self.change_tab(id, |t| (t.info.group, t.info.pinned) = (group, false));
            }
            "onglet-groupe-neuf" => {
                let group = self.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
                let color = view::GROUP_COLORS[group as usize % view::GROUP_COLORS.len()].0.into();
                self.groups.push(Group { id: group, color, ..Group::default() });
                self.change_tab(id, |t| (t.info.group, t.info.pinned) = (group, false));
            }
            "onglet-espace" => {
                let space = msg.v.parse().unwrap_or(0);
                if id == self.active {
                    let next = self.visible().find(|t| t.info.id != id).map(|t| t.info.id);
                    self.change_tab(id, |t| (t.info.space, t.info.group) = (space, 0));
                    match next {
                        Some(next) => self.activate(next),
                        None => self.space = space,
                    }
                } else {
                    self.change_tab(id, |t| (t.info.space, t.info.group) = (space, 0));
                }
            }
            "onglet-autres" => {
                self.done_menu();
                self.close_others(id);
            }
            "groupe-plie" => {
                if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                    group.folded = !group.folded;
                }
                self.save_soon();
            }
            "groupe-nom" | "groupe-couleur" => {
                if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                    if msg.a == "groupe-nom" {
                        group.name = msg.v.chars().take(40).collect();
                    } else {
                        group.color.clone_from(&msg.v);
                    }
                }
                self.keep_menu(msg.a == "groupe-nom");
            }
            "groupe-defaire" => {
                self.tabs.iter_mut().filter(|t| t.info.group == id).for_each(|t| t.info.group = 0);
                self.arrange();
                self.done_menu();
            }
            "groupe-fermer" => {
                self.done_menu();
                let ids: Vec<u32> = self.tabs.iter().filter(|t| t.info.group == id).map(|t| t.info.id).collect();
                ids.into_iter().for_each(|id| self.close(id));
            }
            "espace" => {
                self.done_menu();
                self.go_to_space(id);
            }
            "espace-plus" => {
                let id = self.spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1;
                self.spaces.push(Space { id, name: format!("Espace {}", id + 1) });
                self.go_to_space(id);
                self.shown = Shown::Spaces;
                self.show_menu();
            }
            "espace-nom" => {
                if let Some(space) = self.spaces.iter_mut().find(|s| s.id == id) {
                    space.name = msg.v.chars().take(40).collect();
                }
                self.keep_menu(true);
            }
            "espace-moins" => {
                self.spaces.retain(|s| s.id != id);
                self.tabs.iter_mut().filter(|t| t.info.space == id).for_each(|t| t.info.space = 0);
                self.space = 0;
                self.arrange();
                self.done_menu();
            }
            _ => return false,
        }
        true
    }

    pub(super) fn menu(&self) -> Menu {
        match &self.shown {
            Shown::Main => view::menu(&self.store.config, !self.store.session.closed.is_empty()),
            Shown::Spaces => view::space_menu(&self.spaces, self.space),
            Shown::Tab(id) => {
                let tab = self.tabs.iter().find(|t| t.info.id == *id);
                tab.map(|t| view::tab_menu(&t.info, &self.groups, &self.spaces)).unwrap_or_default()
            }
            Shown::Panels => {
                let here = self.tabs.iter().find(|t| t.info.id == self.active).map_or("", |t| t.info.url.as_str());
                view::panel_menu(&self.store.config.panels, self.shown_panel(), here)
            }
            Shown::Media => view::player_menu(&self.players),
            Shown::Extensions => {
                let loaded = super::extensions();
                let mut running = ext::list(&self.store.config.extensions);
                running.retain(|(e, on)| *on && ext::is_loaded(loaded, &e.dir));
                view::extension_menu(&running.into_iter().map(|e| e.0).collect::<Vec<_>>(), self.shown_panel())
            }
            Shown::Profiles => view::profile_menu(&profiles::list(base_dir()), profiles::current()),
            Shown::Site => match self.tabs.iter().find(|t| t.info.id == self.active) {
                Some(tab) => {
                    let none = Default::default();
                    view::site_menu(&tab.info, &self.store.config, self.blocked.get(&self.active).unwrap_or(&none))
                }
                None => Menu::default(),
            },
            Shown::Logins(html) => Menu { html: html.clone(), height: 0 },
            Shown::Group(id) => self.groups.iter().find(|g| g.id == *id).map(view::group_menu).unwrap_or_default(),
        }
    }

    /// Redessine le menu ouvert, à sa nouvelle hauteur.
    pub(super) fn show_menu(&mut self) {
        let height = self.menu().height;
        let (x, y) = self.menu_at;
        self.show_popup(Popup::Menu, x.max(0), y, 310, height);
    }

    fn shown_panel(&self) -> Option<&str> {
        self.docked.iter().find(|t| t.info.id == self.panel).map(|t| t.origin.as_str())
    }

    fn done_menu(&mut self) -> bool {
        self.close_popup();
        self.save_soon();
        true
    }

    /// `typing` : le champ du menu est en cours de saisie, le redessiner y perdrait le curseur.
    fn keep_menu(&mut self, typing: bool) {
        if typing {
            let html = self.menu().html;
            self.pop.sent.insert("pop", html);
        }
        self.save_soon();
    }

    fn change_tab(&mut self, id: u32, change: impl FnOnce(&mut Tab)) {
        if let Some(tab) = self.tab(id) {
            change(tab);
        }
        self.arrange();
        self.done_menu();
    }

    /// Épinglés d'abord, groupes d'un seul tenant, groupes vides oubliés.
    pub(super) fn arrange(&mut self) {
        let infos: Vec<TabInfo> = self.tabs.iter().map(|t| t.info.clone()).collect();
        let place = order(&infos);
        self.tabs.sort_by_key(|t| place.iter().position(|id| *id == t.info.id));
        self.groups.retain(|g| infos.iter().any(|t| t.group == g.id));
        self.save_soon();
    }

    /// Onglets de l'espace affiché.
    pub(super) fn visible(&self) -> impl DoubleEndedIterator<Item = &Tab> + use<'_> {
        self.tabs.iter().filter(|t| t.info.space == self.space)
    }

    pub(super) fn duplicate(&mut self, id: u32) {
        if let Some(info) = self.tabs.iter().find(|t| t.info.id == id).map(|t| t.info.clone()) {
            self.close_popup();
            self.open(&info.url, info.private, false, Some(id));
        }
    }

    pub(super) fn close_others(&mut self, id: u32) {
        let others = self.visible().filter(|t| t.info.id != id && !t.info.pinned).map(|t| t.info.id);
        let others: Vec<u32> = others.collect();
        others.into_iter().for_each(|id| self.close(id));
    }

    pub(super) fn go_to_space(&mut self, id: u32) {
        self.space = id;
        let last = self.visible().max_by_key(|t| t.used).map(|t| t.info.id);
        match last {
            Some(tab) => self.activate(tab),
            None => self.open(super::NEWTAB, false, false, None),
        }
    }

    pub(super) fn saved_tabs(&self) -> Vec<SavedTab> {
        let kept = self.tabs.iter().filter(|t| t.kept());
        kept.map(|t| SavedTab {
            url: t.info.url.clone(),
            title: t.info.title.clone(),
            pinned: t.info.pinned,
            group: t.info.group,
            space: t.info.space,
            seen: t.seen,
        })
        .collect()
    }
}

fn order(tabs: &[TabInfo]) -> Vec<u32> {
    let mut keyed: Vec<(bool, usize, usize, u32)> = tabs
        .iter()
        .enumerate()
        .map(|(n, t)| {
            let first = tabs.iter().position(|o| t.group != 0 && o.group == t.group && !o.pinned).unwrap_or(n);
            (!t.pinned, if t.pinned { n } else { first }, n, t.id)
        })
        .collect();
    keyed.sort_unstable();
    keyed.into_iter().map(|k| k.3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_tabs_lead_and_groups_stay_together() {
        let tab = |id, group, pinned| TabInfo { id, group, pinned, ..TabInfo::default() };
        let tabs = [tab(1, 0, false), tab(2, 7, false), tab(3, 0, false), tab(4, 7, false), tab(5, 0, true)];
        assert_eq!(order(&tabs), [5, 1, 2, 4, 3]);
    }
}
