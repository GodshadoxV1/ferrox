//! Productivité : minuteurs, tâches, notes et journal des séances. Le compte vit ici, pas dans la page :
//! fermer l'onglet ou l'application ne l'arrête pas.

use crate::{
    store::now,
    view::{esc, icon},
    widgets::Widget,
};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

const MAX_LOG: usize = 5_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Travail,
    Pause,
    Longue,
    Minuteur,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Travail => "Travail",
            Self::Pause => "Pause",
            Self::Longue => "Longue pause",
            Self::Minuteur => "Minuteur",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timer {
    /// Widget d'où il vient : ses réglages décident de la suite.
    pub widget: u32,
    pub phase: Phase,
    /// Fin prévue (secondes Unix), ou 0 en pause.
    pub end: u64,
    /// Temps restant quand il est en pause.
    pub left: u64,
    pub total: u64,
}

impl Timer {
    pub fn left(&self) -> u64 {
        if self.end == 0 { self.left } else { self.end.saturating_sub(now()) }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: u32,
    pub text: String,
    /// Date de réalisation, 0 si elle reste à faire.
    pub done: u64,
    /// Minutes de travail passées dessus.
    pub minutes: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub end: u64,
    pub minutes: u32,
    /// Tâche choisie pour la séance, en toutes lettres : elle peut être supprimée ensuite.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub task: String,
}

/// Date notée dans le calendrier.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    pub id: u32,
    /// « 2026-12-31 » : l'ordre alphabétique est celui des dates.
    pub day: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Focus {
    pub timers: Vec<Timer>,
    pub tasks: Vec<Task>,
    /// Tâche sur laquelle portent les séances, 0 pour aucune.
    pub task: u32,
    pub notes: String,
    /// Séances de travail terminées.
    pub log: Vec<Entry>,
    pub events: Vec<Event>,
    /// Séances depuis la dernière longue pause.
    pub cycle: u32,
}

impl Focus {
    pub fn timer(&self, widget: u32) -> Option<&Timer> {
        self.timers.iter().find(|t| t.widget == widget)
    }

    pub fn start(&mut self, widget: &Widget, phase: Phase) {
        let key = match phase {
            Phase::Travail => "travail",
            Phase::Pause => "pause",
            Phase::Longue => "longue",
            Phase::Minuteur => "duree",
        };
        let total = u64::from(widget.number(key).max(1)) * 60;
        self.timers.retain(|t| t.widget != widget.id);
        self.timers.push(Timer { widget: widget.id, phase, end: now() + total, left: 0, total });
    }

    pub fn toggle(&mut self, widget: u32) {
        if let Some(timer) = self.timers.iter_mut().find(|t| t.widget == widget) {
            if timer.end == 0 {
                timer.end = now() + timer.left;
            } else {
                (timer.left, timer.end) = (timer.left(), 0);
            }
        }
    }

    pub fn stop(&mut self, widget: u32) {
        self.timers.retain(|t| t.widget != widget);
    }

    /// Une séance de travail est en cours.
    pub fn working(&self) -> bool {
        self.timers.iter().any(|t| t.phase == Phase::Travail && t.end != 0)
    }

    /// Prochaine échéance, en secondes.
    pub fn next(&self) -> Option<u64> {
        self.timers.iter().filter(|t| t.end != 0).map(Timer::left).min()
    }

    /// Retire les minuteurs arrivés à terme, note le travail fait et rend, pour chacun, la phase qui suit.
    pub fn finish(&mut self, cycle: impl Fn(u32) -> u32) -> Vec<(u32, Phase, Option<Phase>)> {
        let time = now();
        let (over, left) = std::mem::take(&mut self.timers).into_iter().partition(|t| t.end != 0 && t.end <= time);
        self.timers = left;
        let over: Vec<Timer> = over;
        over.into_iter()
            .map(|t| {
                let next = match t.phase {
                    Phase::Travail => {
                        let minutes = (t.total / 60) as u32;
                        let task = self.tasks.iter_mut().find(|task| task.id == self.task).map(|task| {
                            task.minutes += minutes;
                            task.text.clone()
                        });
                        self.log.push(Entry { end: t.end, minutes, task: task.unwrap_or_default() });
                        if self.log.len() > MAX_LOG {
                            self.log.remove(0);
                        }
                        self.cycle += 1;
                        if self.cycle >= cycle(t.widget).max(1) {
                            self.cycle = 0;
                            Some(Phase::Longue)
                        } else {
                            Some(Phase::Pause)
                        }
                    }
                    Phase::Pause | Phase::Longue => Some(Phase::Travail),
                    Phase::Minuteur => None,
                };
                (t.widget, t.phase, next)
            })
            .collect()
    }

    pub fn add_task(&mut self, text: &str) {
        let text: String = text.trim().chars().take(300).collect();
        if !text.is_empty() && self.tasks.len() < 500 {
            let id = self.tasks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            self.tasks.push(Task { id, text, ..Task::default() });
        }
    }

    pub fn add_event(&mut self, day: &str, text: &str) {
        let text: String = text.trim().chars().take(200).collect();
        let valid = day.len() == 10
            && day.bytes().enumerate().all(|(n, b)| if n == 4 || n == 7 { b == b'-' } else { b.is_ascii_digit() });
        if valid && !text.is_empty() && self.events.len() < 1000 {
            let id = self.events.iter().map(|e| e.id).max().unwrap_or(0) + 1;
            self.events.push(Event { id, day: day.into(), text });
            self.events.sort_by(|a, b| a.day.cmp(&b.day));
        }
    }

    pub fn current_task(&self) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == self.task && t.done == 0)
    }

    /// Temps par tâche depuis `since`, la plus travaillée d'abord.
    pub fn by_task(&self, since: u64) -> Vec<(&str, u32)> {
        let mut out: Vec<(&str, u32)> = Vec::new();
        for entry in self.log.iter().filter(|e| e.end > since && !e.task.is_empty()) {
            match out.iter_mut().find(|(task, _)| *task == entry.task) {
                Some((_, minutes)) => *minutes += entry.minutes,
                None => out.push((&entry.task, entry.minutes)),
            }
        }
        out.sort_by_key(|(_, minutes)| std::cmp::Reverse(*minutes));
        out
    }

    pub fn check_task(&mut self, id: u32) {
        if self.task == id {
            self.task = 0;
        }
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            task.done = if task.done == 0 { now() } else { 0 };
        }
    }
}

// ---------------------------------------------------------------- rendu

/// « 45 min », « 1 h 05 ».
pub fn length(minutes: u32) -> String {
    if minutes < 60 { format!("{minutes} min") } else { format!("{} h {:02}", minutes / 60, minutes % 60) }
}

pub fn timer(widget: &Widget, focus: &Focus) -> String {
    let pomodoro = widget.kind == "pomodoro";
    let id = widget.id;
    let first = if pomodoro { Phase::Travail } else { Phase::Minuteur };
    let button = |action: &str, name: &str, label: &str, class: &str| {
        format!(
            r#"<button class="rond{class}" data-a="{action}" data-id="{id}" title="{label}" aria-label="{label}">{}</button>"#,
            icon(name)
        )
    };
    let (phase, left, total, end) = match focus.timer(id) {
        Some(t) => (t.phase, t.left(), t.total, t.end),
        None => {
            let total = u64::from(widget.number(if pomodoro { "travail" } else { "duree" })) * 60;
            (first, total, total, 0)
        }
    };
    let running = focus.timer(id).is_some();
    let mut buttons = match (running, end) {
        (false, _) => button("minuteur-go", "lecture", "Démarrer", " fort"),
        (true, 0) => button("minuteur-pause", "lecture", "Reprendre", " fort"),
        _ => button("minuteur-pause", "pause", "Mettre en pause", " fort"),
    };
    if running {
        buttons += &button("minuteur-stop", "stop", "Arrêter", "");
    }
    if pomodoro && !running {
        buttons += &button("minuteur-repos", "tasse", "Commencer une pause", "");
    }
    let dots = if pomodoro {
        let dots: String = (0..widget.number("cycle"))
            .map(|n| if n < focus.cycle { r#"<i class="fait"></i>"# } else { "<i></i>" })
            .collect();
        format!(r#"<div class="points" title="Séances avant la longue pause">{dots}</div>"#)
    } else {
        String::new()
    };
    let task = focus.current_task().filter(|_| pomodoro);
    let task = task.map(|t| format!(r#"<p class="en-cours" title="{0}">{0}</p>"#, esc(&t.text))).unwrap_or_default();
    format!(
        r#"<h3>{}</h3>{task}<div class="compte" data-fin="{end}" data-reste="{left}" data-total="{total}"><span role="timer"></span><progress max="{total}" value="{}"></progress></div>{dots}<div class="commandes">{buttons}</div>"#,
        phase.name(),
        total.saturating_sub(left),
    )
}

pub fn tasks(focus: &Focus) -> String {
    let mut out = format!(
        r#"<h3>Tâches<small>{} à faire</small></h3><input id="tache" class="champ" data-touches="tache-plus" placeholder="Ajouter une tâche, puis Entrée" aria-label="Nouvelle tâche" maxlength="300" autocomplete="off"><div class="defile">"#,
        focus.tasks.iter().filter(|t| t.done == 0).count()
    );
    let mut list: Vec<&Task> = focus.tasks.iter().collect();
    list.sort_by_key(|t| (t.done != 0, std::cmp::Reverse(t.done)));
    for task in list {
        let mut more = String::new();
        if task.minutes > 0 {
            more = format!("<small>{}</small>", length(task.minutes));
        }
        if task.done == 0 {
            let on = focus.task == task.id;
            _ = write!(
                more,
                r#"<button class="x viser" data-a="tache-choix" data-id="{}" aria-pressed="{on}" title="{label}" aria-label="{label}">{}</button>"#,
                task.id,
                icon("cible"),
                label = if on { "Tâche des séances en cours" } else { "Travailler sur cette tâche" },
            );
        }
        _ = write!(
            out,
            r#"<div class="tache{}"><button role="checkbox" aria-checked="{}" data-a="tache-faite" data-id="{id}">{}<span>{}</span></button>{more}<button class="x" data-a="tache-moins" data-id="{id}" aria-label="Supprimer la tâche">{}</button></div>"#,
            if task.done == 0 { "" } else { " faite" },
            task.done != 0,
            icon("coche"),
            esc(&task.text),
            icon("x"),
            id = task.id,
        );
    }
    if focus.tasks.iter().any(|t| t.done != 0) {
        out += r#"<button class="btn large" data-a="taches-menage">Retirer les tâches faites</button>"#;
    }
    out + "</div>"
}

/// Le mois est dessiné par `accueil.js`, qui connaît la date et la langue de l'ordinateur.
pub fn calendar(widget: &Widget, focus: &Focus) -> String {
    let days: Vec<&str> = focus.events.iter().map(|e| e.day.as_str()).collect();
    let mut out = format!(
        r#"<h3 class="mois-nom"><button class="x" data-mois="-1" aria-label="Mois précédent">{}</button><span></span><button class="x" data-mois="1" aria-label="Mois suivant">{}</button></h3><div class="mois" data-notes="{}"></div>"#,
        icon("back"),
        icon("forward"),
        esc(&days.join(" ")),
    );
    if widget.get("agenda") == "oui" {
        out += r#"<div class="defile">"#;
        for event in &focus.events {
            _ = write!(
                out,
                r#"<div class="tache" data-passe="{day}"><span class="corps"><small data-date-courte="{day}"></small> {}</span><button class="x" data-a="date-moins" data-id="{}" aria-label="Supprimer : {0}">{}</button></div>"#,
                esc(&event.text),
                event.id,
                icon("x"),
                day = esc(&event.day),
            );
        }
        _ = write!(
            out,
            r#"</div><div class="commandes"><input id="jour-{id}" class="champ" type="date" aria-label="Date"><input id="texte-{id}" class="champ" placeholder="Ajouter une date" aria-label="Événement" maxlength="200" autocomplete="off"><button class="rond" data-a="date-plus" data-lit="jour-{id} texte-{id}" data-vider aria-label="Ajouter">{}</button></div>"#,
            icon("plus"),
            id = widget.id,
        );
    }
    out
}

/// Les jours dépendent du fuseau de l'ordinateur : `accueil.js` les regroupe.
pub fn stats(widget: &Widget, focus: &Focus) -> String {
    let since = now().saturating_sub(400 * 86_400);
    let log: Vec<String> =
        focus.log.iter().filter(|e| e.end > since).map(|e| format!("{}:{}", e.end, e.minutes)).collect();
    let mut tasks = String::new();
    for (task, minutes) in focus.by_task(now().saturating_sub(7 * 86_400)).into_iter().take(5) {
        _ = write!(tasks, "<li><span>{}</span>{}</li>", esc(task), length(minutes));
    }
    if !tasks.is_empty() {
        tasks = format!(r#"<ul class="par-tache" aria-label="Temps par tâche, 7 jours">{tasks}</ul>"#);
    }
    format!(
        r#"<h3>Suivi</h3><div class="suivi" data-suivi="{}" data-objectif="{}"></div>{tasks}"#,
        log.join(" "),
        widget.number("objectif"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::preset;

    #[test]
    fn a_session_is_logged_once_and_leads_to_a_break() {
        let widget = preset("travail").into_iter().find(|w| w.kind == "pomodoro").unwrap();
        let mut focus = Focus::default();
        focus.start(&widget, Phase::Travail);
        assert!(focus.working() && focus.next().is_some_and(|s| s > 1490));
        assert!(focus.finish(|_| 2).is_empty());
        focus.toggle(widget.id);
        assert!(!focus.working() && focus.next().is_none() && focus.finish(|_| 2).is_empty());
        focus.toggle(widget.id);
        for expected in [Phase::Pause, Phase::Longue] {
            focus.start(&widget, Phase::Travail);
            focus.timers[0].end = 1;
            assert_eq!(focus.finish(|_| 2), [(widget.id, Phase::Travail, Some(expected))]);
        }
        assert_eq!((focus.log.len(), focus.log[0].minutes, focus.cycle), (2, 25, 0));
        assert!(focus.finish(|_| 2).is_empty());
    }

    #[test]
    fn dates_are_checked_and_sorted() {
        let mut focus = Focus::default();
        for (day, text) in
            [("2027-01-02", "b"), ("2026-12-31", "a"), ("hier", "x"), ("2026-12-31", " "), ("2026-1-311", "x")]
        {
            focus.add_event(day, text);
        }
        assert_eq!(focus.events.iter().map(|e| e.text.as_str()).collect::<String>(), "ab");
    }

    #[test]
    fn sessions_count_for_the_chosen_task() {
        let widget = preset("travail").into_iter().find(|w| w.kind == "pomodoro").unwrap();
        let mut focus = Focus::default();
        focus.add_task("Écrire <le> rapport");
        focus.add_task("Lire");
        for task in [1, 1, 2, 0] {
            focus.task = task;
            focus.start(&widget, Phase::Travail);
            focus.timers[0].end = now() - 1;
            focus.finish(|_| 4);
        }
        assert_eq!(focus.by_task(0), [("Écrire <le> rapport", 50), ("Lire", 25)]);
        assert_eq!((focus.tasks[0].minutes, focus.log.len()), (50, 4));
        assert!(stats(&widget, &focus).contains("Écrire &lt;le&gt; rapport</span>50 min"));
        focus.task = 1;
        assert!(timer(&widget, &focus).contains("&lt;le&gt;"));
        focus.check_task(1);
        assert_eq!((focus.task, length(65).as_str()), (0, "1 h 05"));
        // La tâche supprimée garde son temps dans le suivi.
        focus.tasks.clear();
        assert_eq!(focus.by_task(0).len(), 2);
    }

    #[test]
    fn tasks_are_kept_in_order() {
        let mut focus = Focus::default();
        focus.add_task("  ");
        focus.add_task("<b>a</b>");
        focus.add_task("b");
        focus.check_task(1);
        let html = tasks(&focus);
        assert!(html.contains("1 à faire") && !html.contains("<b>") && html.find(">b<") < html.find("&lt;b"));
    }
}
