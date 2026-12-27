//! Tableau de bord : ce que consomment Ferrox et chaque onglet, d'après le gestionnaire de tâches de Chromium.

use crate::{
    downloads::Download,
    focus::length,
    store::Store,
    view::{TabInfo, esc, icon, page_head, size},
};
use cef::*;
use std::{fmt::Write, fs, path::Path};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub name: String,
    pub kind: &'static str,
    /// Pour cent d'un cœur.
    pub cpu: f64,
    /// Octets ; négatif tant que Chromium ne l'a pas mesuré.
    pub memory: i64,
    /// Onglet affiché par ce processus.
    pub tab: Option<u32>,
}

/// `tabs` : numéro du navigateur chez CEF, numéro de l'onglet. À appeler sur le fil de l'interface.
/// Chromium ne mesure que tant que `manager` existe : le garder d'une lecture à l'autre, puis le lâcher.
pub fn read(manager: &TaskManager, tabs: &[(i32, u32)]) -> Vec<Process> {
    let mut ids = vec![0; manager.tasks_count()];
    if ids.is_empty() || manager.task_ids_list(Some(&mut ids)) == 0 {
        return Vec::new();
    }
    let owners: Vec<(i64, u32)> = tabs.iter().map(|(b, t)| (manager.task_id_for_browser_id(*b), *t)).collect();
    let mut list: Vec<Process> = ids
        .into_iter()
        .filter_map(|id| {
            task(manager, id).map(|(info, name)| Process {
                name,
                kind: kind(info.type_),
                cpu: if info.cpu_usage.is_finite() { info.cpu_usage.max(0.0) } else { 0.0 },
                memory: info.memory,
                tab: owners.iter().find(|o| o.0 == id).map(|o| o.1),
            })
        })
        .collect();
    list.sort_by_key(|p| std::cmp::Reverse(p.memory));
    list
}

/// `TaskManager::task_info` du paquet `cef` remplit une copie et la jette : on appelle CEF directement.
fn task(manager: &TaskManager, id: i64) -> Option<(TaskInfo, String)> {
    let mut raw: sys::cef_task_info_t = TaskInfo::default().into();
    // SAFETY: `get_raw` rend le pointeur que `manager` garde en vie pendant tout l'appel ; `raw` porte sa taille,
    // et son titre, alloué par CEF, n'est libéré qu'une fois, après avoir été copié.
    unsafe {
        let pointer = manager.get_raw();
        let found = (*pointer).get_task_info.is_some_and(|read| read(pointer, id, &mut raw) != 0);
        let info = TaskInfo::from(raw);
        let name = info.title.to_string();
        sys::cef_string_utf16_clear(&mut raw.title);
        found.then_some((info, name))
    }
}

fn kind(type_: TaskType) -> &'static str {
    match type_ {
        TaskType::BROWSER => "Navigateur",
        TaskType::GPU => "Affichage",
        TaskType::RENDERER => "Page",
        TaskType::EXTENSION => "Extension",
        TaskType::DEDICATED_WORKER | TaskType::SHARED_WORKER | TaskType::SERVICE_WORKER => "Script de fond",
        TaskType::UTILITY => "Service",
        _ => "Système",
    }
}

pub fn memory(list: &[Process]) -> i64 {
    list.iter().map(|p| p.memory.max(0)).sum()
}

pub fn cpu(list: &[Process]) -> f64 {
    list.iter().map(|p| p.cpu).sum()
}

/// Place occupée par un dossier. Lent : hors du fil de l'interface.
pub fn weigh(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => weigh(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

pub struct Facts<'a> {
    pub processes: &'a [Process],
    pub tabs: &'a [&'a TabInfo],
    pub downloads: &'a [Download],
    /// Cache de Chromium ; rien tant qu'il n'est pas pesé.
    pub cache: Option<u64>,
    pub blocked: u32,
    pub day: u32,
}

pub fn page(store: &Store, facts: &Facts) -> String {
    let mut out = page_head("tableau");
    let list = facts.processes;
    let asleep = facts.tabs.iter().filter(|t| t.asleep).count();
    let running: Vec<&Download> = facts.downloads.iter().filter(|d| d.active()).collect();
    let speed: i64 = running.iter().map(|d| d.speed).sum();
    let worked: u32 =
        store.focus.log.iter().filter(|e| e.end > crate::store::now().saturating_sub(86_400)).map(|e| e.minutes).sum();
    let left = store.focus.tasks.iter().filter(|t| t.done == 0).count();
    let unknown = || "…".to_owned();
    out += r#"<div class="chiffres">"#;
    for (name, value, note) in [
        (
            "Mémoire",
            if memory(list) == 0 { unknown() } else { size(memory(list)) },
            format!("{} processus", list.len()),
        ),
        (
            "Processeur",
            if memory(list) == 0 { unknown() } else { format!("{:.0} %", cpu(list)) },
            "100 % : un cœur entier".into(),
        ),
        ("Onglets", facts.tabs.len().to_string(), format!("{asleep} en veille")),
        (
            "Téléchargements",
            running.len().to_string(),
            if speed > 0 { format!("{}/s", size(speed)) } else { "en cours".into() },
        ),
        ("Cache", facts.cache.map_or_else(unknown, |c| size(c as i64)), "sur le disque".into()),
        ("Traqueurs bloqués", facts.blocked.to_string(), "depuis le démarrage".into()),
        ("Travail", length(worked), "dernières 24 h".into()),
        ("Tâches", left.to_string(), "à faire".into()),
    ] {
        _ = write!(out, "<div><span>{name}</span><b>{value}</b><small>{note}</small></div>");
    }
    out += "</div>";
    let sites = spent(store, facts.day);
    if !sites.is_empty() {
        out += r#"<h2>Temps passé aujourd’hui</h2><div class="liste">"#;
        for (site, minutes) in sites.into_iter().take(8) {
            _ = write!(
                out,
                r#"<div class="element"><span class="corps coupe">{}</span><span>{}</span></div>"#,
                esc(site),
                length(minutes)
            );
        }
        out += "</div>";
    }
    out += r#"<h2>Processus</h2><p class="note">Mesures de Chromium. Mettre un onglet en veille libère sa mémoire ; il se recharge quand vous y revenez.</p>"#;
    if list.is_empty() {
        return out + r#"<p class="vide-page">Mesure en cours…</p>"#;
    }
    out += r#"<table class="processus"><thead><tr><th>Nom</th><th>Type</th><th>Processeur</th><th>Mémoire</th><th></th></tr></thead><tbody>"#;
    for process in list {
        let tab = process.tab.and_then(|id| facts.tabs.iter().find(|t| t.id == id));
        // Le titre d'un onglet privé ne quitte pas cet onglet.
        let name = match tab {
            Some(tab) if tab.private => "Onglet privé".into(),
            Some(tab) if !tab.title.is_empty() => esc(&tab.title),
            _ => esc(&process.name),
        };
        _ = write!(
            out,
            r#"<tr><td class="coupe" title="{name}">{name}</td><td>{}</td><td>{:.0} %</td><td>{}</td><td>{}</td></tr>"#,
            process.kind,
            process.cpu,
            if process.memory <= 0 { unknown() } else { size(process.memory) },
            tab.filter(|t| !t.url.starts_with("ferrox://tableau")).map_or_else(String::new, |tab| format!(
                r#"<button class="ico" data-a="endormir" data-id="{}" title="Mettre en veille" aria-label="Mettre en veille : {name}">{}</button>"#,
                tab.id,
                icon("lune")
            )),
        );
    }
    out + "</tbody></table>"
}

/// Temps passé ce jour-là, site par site, du plus long au plus court.
pub fn spent(store: &Store, day: u32) -> Vec<(&str, u32)> {
    let mut list: Vec<(&str, u32)> =
        store.time.get(&day).into_iter().flatten().map(|(site, minutes)| (site.as_str(), *minutes)).collect();
    list.sort_by_key(|(_, minutes)| std::cmp::Reverse(*minutes));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_titles_stay_out_and_names_are_escaped() {
        let mut store = Store::load(Path::new("/nulle-part"));
        store.time.entry(3).or_default().extend([("a.fr".into(), 4), ("b.fr".into(), 90)]);
        assert_eq!(spent(&store, 3), [("b.fr", 90), ("a.fr", 4)]);
        assert!(spent(&store, 4).is_empty());
        let tabs = [
            TabInfo { id: 1, title: "Secret".into(), private: true, ..TabInfo::default() },
            TabInfo { id: 2, title: "<b>x</b>".into(), asleep: true, ..TabInfo::default() },
        ];
        let process =
            |id, memory| Process { name: "Onglet : Secret".into(), kind: "Page", cpu: 1.4, memory, tab: Some(id) };
        let processes = [process(1, 2_000_000), process(2, -1)];
        let tabs: Vec<&TabInfo> = tabs.iter().collect();
        let html = page(
            &store,
            &Facts { processes: &processes, tabs: &tabs, downloads: &[], cache: None, blocked: 0, day: 3 },
        );
        assert!(!html.contains("Secret") && !html.contains("<b>x") && html.contains("Onglet privé"));
        assert!(
            html.contains("1 en veille") && html.contains("1 h 30") && html.contains("2 Mo") || html.contains("2,0 Mo")
        );
    }
}
