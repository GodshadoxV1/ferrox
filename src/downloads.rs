//! Page des téléchargements : en cours, interrompus, terminés, rangés par genre.

use crate::{
    nav,
    store::Fetched,
    view::{esc, icon, page_head, size},
};
use std::{
    fmt::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DlState {
    #[default]
    Running,
    Paused,
    Done,
    Failed,
}

/// Téléchargement de cette session, fait par Ferrox ou par Prism.
#[derive(Clone, Debug, Default)]
pub struct Download {
    pub id: u32,
    /// Numéro chez Prism ; vide pour un téléchargement de Ferrox.
    pub prism: String,
    pub url: String,
    pub path: PathBuf,
    pub received: i64,
    pub total: i64,
    /// Octets par seconde.
    pub speed: i64,
    pub state: DlState,
    pub error: String,
    /// Vient d'un onglet privé : montré pendant la session, jamais enregistré.
    pub private: bool,
}

impl Download {
    pub fn percent(&self) -> i32 {
        if self.total > 0 { (self.received.clamp(0, self.total) * 100 / self.total) as i32 } else { 0 }
    }

    pub fn active(&self) -> bool {
        matches!(self.state, DlState::Running | DlState::Paused)
    }
}

fn duration(seconds: i64) -> String {
    match seconds {
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} min {:02} s", s / 60, s % 60),
        s => format!("{} h {:02} min", s / 3600, s % 3600 / 60),
    }
}

/// Genres de fichiers : identifiant, nom (et dossier de rangement), extensions.
pub const KINDS: [(&str, &str, &[&str]); 7] = [
    ("images", "Images", &["png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "bmp", "ico", "heic", "tif", "tiff", "psd"]),
    ("videos", "Vidéos", &["mp4", "webm", "mkv", "mov", "avi", "m4v", "mpg", "mpeg", "wmv", "flv"]),
    ("musique", "Musique", &["mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "wma", "aiff", "mid"]),
    (
        "documents",
        "Documents",
        &[
            "pdf", "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp", "epub",
            "html", "htm", "json", "xml", "pages", "numbers", "key",
        ],
    ),
    ("archives", "Archives", &["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst", "iso"]),
    (
        "programmes",
        "Programmes",
        &["exe", "msi", "dmg", "pkg", "deb", "rpm", "appimage", "apk", "jar", "bat", "cmd", "ps1", "sh", "app", "crx"],
    ),
    ("autres", "Autres", &[]),
];

/// Genre d'un fichier d'après son extension.
pub fn kind(path: &Path) -> &'static (&'static str, &'static str, &'static [&'static str]) {
    let extension = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    KINDS.iter().find(|k| k.2.contains(&extension.as_str())).unwrap_or(&KINDS[6])
}

/// Sous-dossier où ranger un fichier.
pub fn folder(path: &Path) -> &'static str {
    kind(path).1
}

fn name(path: &Path, url: &str) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if name.is_empty() { nav::short(url).into() } else { name }
}

fn button(action: &str, image: &str, label: &str, id: usize) -> String {
    format!(
        r#"<button class="ico" data-a="{action}" data-id="{id}" title="{label}" aria-label="{label}">{}</button>"#,
        icon(image)
    )
}

/// Partie redessinée à chaque mesure : en cours, puis ce que la session garde pour elle.
pub fn running(list: &[Download]) -> String {
    let mut out = String::new();
    let active: Vec<&Download> = list.iter().filter(|d| d.active()).collect();
    if !active.is_empty() {
        let speed: i64 = active.iter().map(|d| d.speed).sum();
        let speed = if speed > 0 { format!(" · {}/s", size(speed)) } else { String::new() };
        _ = write!(out, r#"<h2>En cours · {}{speed}</h2><div class="liste">"#, active.len());
        for d in active.iter().rev() {
            let id = d.id as usize;
            let total = if d.total > 0 { size(d.total) } else { "taille inconnue".into() };
            let rest = match (d.state, d.speed) {
                (DlState::Paused, _) => "en pause".into(),
                (_, 0) => "en attente".into(),
                (_, speed) if d.total > 0 => {
                    format!("{}/s · reste {}", size(speed), duration((d.total - d.received).max(0) / speed))
                }
                (_, speed) => format!("{}/s", size(speed)),
            };
            let toggle = if d.state == DlState::Paused {
                button("dl-pause", "lecture", "Reprendre", id)
            } else {
                button("dl-pause", "pause", "Mettre en pause", id)
            };
            _ = write!(
                out,
                r#"<div class="element dl"><div class="corps"><span class="titre coupe">{}</span>{}<progress max="100" {}></progress><span class="adresse">{} sur {total} · {rest}</span></div>{toggle}{}</div>"#,
                esc(&name(&d.path, &d.url)),
                if d.prism.is_empty() { "" } else { r#"<span class="puce">Prism</span>"# },
                if d.total > 0 { format!(r#"value="{}""#, d.percent()) } else { String::new() },
                size(d.received),
                button("dl-stop", "x", "Annuler", id),
            );
        }
        out += "</div>";
    }
    let mut private = String::new();
    for d in list.iter().filter(|d| !d.active()).rev() {
        let id = d.id as usize;
        let failed = d.state == DlState::Failed;
        let state = match (failed, d.error.as_str()) {
            (false, _) => size(d.received.max(d.total)),
            (_, "") => "Interrompu".into(),
            (_, error) => error.into(),
        };
        _ = write!(
            private,
            r#"<div class="element dl"><div class="corps"><span class="titre coupe">{}</span><span class="adresse">{}</span></div>{}{}</div>"#,
            esc(&name(&d.path, &d.url)),
            esc(&state),
            if failed { button("dl-encore", "reload", "Réessayer", id) } else { String::new() },
            button("dl-oubli", "x", "Retirer de la liste", id),
        );
    }
    if !private.is_empty() {
        _ = write!(
            out,
            r#"<h2>Cette session seulement</h2><p class="note">Venus d’onglets privés ou refusés par Prism : Ferrox n’en gardera aucune trace.</p><div class="liste">{private}</div>"#
        );
    }
    out
}

/// `prism` : phrase sur l'état de Prism, vide si l'intégration est coupée. `view` : genre choisi et recherche.
pub fn page(list: &[Download], old: &[Fetched], prism: &str, view: &(String, String)) -> String {
    let mut out = page_head("downloads");
    if !prism.is_empty() {
        _ = write!(out, r#"<p class="note">{}</p>"#, esc(prism));
    }
    let now = running(list);
    let empty = now.is_empty() && old.is_empty();
    _ = write!(out, r#"<div id="dl-cours">{now}</div>"#);
    if empty {
        return out + "<p>Aucun téléchargement.</p>";
    }
    if old.is_empty() {
        return out;
    }
    _ = write!(
        out,
        r#"<h2>Fichiers</h2><div class="actions"><input class="champ" data-i="dl-cherche" value="{}" placeholder="Rechercher un fichier ou un site" aria-label="Rechercher un fichier ou un site"><button class="btn" data-a="dl-vider">Vider la liste</button><span class="adresse">Les fichiers restent sur le disque.</span></div><div id="dl-finis">{}</div>"#,
        esc(&view.1),
        finished(old, view)
    );
    out
}

/// Fichiers terminés ou interrompus, avec le choix du genre.
pub fn finished(old: &[Fetched], (kind_shown, search): &(String, String)) -> String {
    let mut out = String::from(r#"<div class="choix genres" role="group" aria-label="Genre de fichier">"#);
    let count = |id: &str| match id {
        "" => old.len(),
        "echecs" => old.iter().filter(|f| f.failed).count(),
        id => old.iter().filter(|f| kind(&f.path).0 == id).count(),
    };
    let kinds = KINDS.iter().map(|k| (k.0, k.1));
    for (id, label) in [("", "Tout")].into_iter().chain(kinds).chain([("echecs", "Interrompus")]) {
        let count = count(id);
        if count > 0 || id == kind_shown {
            _ = write!(
                out,
                r#"<button data-a="dl-genre" data-v="{id}" aria-pressed="{}">{label} <small>{count}</small></button>"#,
                id == kind_shown
            );
        }
    }
    out += r#"</div><div class="liste">"#;
    let search = search.to_lowercase();
    let shown = old.iter().enumerate().rev().filter(|(_, f)| {
        let right = match kind_shown.as_str() {
            "" => true,
            "echecs" => f.failed,
            id => kind(&f.path).0 == id,
        };
        right && (name(&f.path, &f.url).to_lowercase().contains(&search) || f.url.to_lowercase().contains(&search))
    });
    let mut any = false;
    for (n, f) in shown.take(300) {
        any = true;
        let there = !f.failed && f.path.exists();
        let state = match (f.failed, there) {
            (true, _) => format!("{} · ", if f.error.is_empty() { "Interrompu" } else { &f.error }),
            (_, true) => String::new(),
            _ => "Fichier déplacé ou supprimé · ".into(),
        };
        _ = write!(
            out,
            r#"<div class="element dl"><div class="corps"><span class="titre coupe{}">{}</span><span class="adresse coupe">{}{} · {}</span></div><time data-t="{}"></time>{}{}</div>"#,
            if there { "" } else { " absent" },
            esc(&name(&f.path, &f.url)),
            esc(&state),
            size(f.size),
            esc(nav::host(&f.url)),
            f.when,
            if there {
                button("dl-ouvrir", "url", "Ouvrir", n)
                    + &button("dl-dossier", "archive", "Afficher dans le dossier", n)
            } else {
                button("dl-refaire", "reload", "Télécharger à nouveau", n)
            },
            button("dl-oublier", "x", "Retirer de la liste", n),
        );
    }
    out + if any { "</div>" } else { "</div><p>Aucun fichier ne correspond.</p>" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_sorted_searched_and_failures_stand_out() {
        assert_eq!(["a.PNG", "b.tar.gz", "c", "d.exe", "e.flac"].map(|p| kind(Path::new(p)).0), [
            "images",
            "archives",
            "autres",
            "programmes",
            "musique"
        ]);
        let file = |path: &str, failed| Fetched {
            url: format!("https://site.fr/{path}"),
            path: path.into(),
            failed,
            error: if failed { "Connexion perdue".into() } else { String::new() },
            ..Fetched::default()
        };
        let old = [file("photo.png", false), file("film.mp4", true)];
        let html = |kind: &str, search: &str| finished(&old, &(kind.into(), search.into()));
        assert!(html("", "").contains("photo.png") && html("", "").contains("Connexion perdue"));
        assert!(html("images", "").contains("photo.png") && !html("images", "").contains("film.mp4"));
        assert!(html("echecs", "").contains("film.mp4") && !html("echecs", "").contains("photo.png"));
        assert!(html("", "PHOTO").contains("photo.png") && !html("", "PHOTO").contains("film.mp4"));
        assert!(html("musique", "").contains("Aucun fichier"));
    }
}
