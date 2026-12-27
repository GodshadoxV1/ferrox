//! Palette de commandes : tout ce que Ferrox sait faire, ouvrir ou retrouver, tapé après « > ».

use crate::{
    keys,
    langue::tr,
    modules,
    nav::{Suggestion, plain},
    settings::SECTIONS,
    store::{Store, Theme},
    view::TabInfo,
};

/// Commandes simples : action, nom, et mots qui la font trouver aussi.
pub const COMMANDS: [(&str, &str, &str); 36] = [
    ("nouveau", "Nouvel onglet", ""),
    ("prive", "Nouvel onglet privé", "incognito navigation privée"),
    ("rouvrir", "Rouvrir l’onglet fermé", "restaurer"),
    ("dupliquer", "Dupliquer l’onglet", "copier"),
    ("epingler", "Épingler ou détacher l’onglet", ""),
    ("muet", "Couper ou rendre le son de l’onglet", "muet silence volume"),
    ("fermer-autres", "Fermer les autres onglets", ""),
    ("fermer-inactifs", "Fermer les onglets inactifs", "vieux inutilisés nettoyer"),
    ("fermer-doubles", "Fermer les onglets en double", "doublons nettoyer"),
    ("capture", "Capturer ce qui est affiché", "écran image photo annoter"),
    ("capture-page", "Capturer toute la page", "écran image photo annoter"),
    ("tout-dormir", "Mettre les autres onglets en veille", "mémoire suspendre libérer"),
    ("travail", "Commencer une séance de travail", "concentration focus pomodoro minuteur"),
    ("clair-sombre", "Passer du clair au sombre", "thème nuit jour"),
    ("accueil-suivant", "Page d’accueil suivante", "disposition"),
    ("fond-precedent", "Fond d’écran précédent", "wallpaper historique"),
    ("fond-suivant", "Fond d’écran suivant", "image wallpaper"),
    ("ambiance", "Lire ou arrêter l’ambiance sonore", "musique sons pluie"),
    ("page:history", "Historique", "onglets fermés"),
    ("page:bookmarks", "Favoris", "marque-pages"),
    ("page:tableau", "Tableau de bord", "memoire processeur ram cpu gestionnaire de taches diagnostic statistiques"),
    ("page:downloads", "Téléchargements", "fichiers"),
    ("page:passwords", "Mots de passe", "coffre comptes"),
    ("page:settings", "Réglages", "paramètres options préférences"),
    ("page:welcome", "Assistant de démarrage", ""),
    ("favori", "Ajouter ou retirer des favoris", "marque-page étoile"),
    ("copier-adresse", "Copier l’adresse de la page", "lien url"),
    ("bande-trouver", "Rechercher dans la page", "chercher"),
    ("imprimer", "Imprimer", "pdf papier"),
    ("source", "Code source de la page", "html"),
    ("outils-dev", "Outils de développement", "console inspecter"),
    ("onglets-cote", "Onglets en haut ou sur le côté", "vertical colonne"),
    ("plein-ecran", "Plein écran", ""),
    ("moteur-verifier", "Vérifier la version de Chromium", "mise à jour sécurité"),
    ("relancer", "Redémarrer Ferrox", ""),
    ("quitter", "Quitter Ferrox", "fermer"),
];

const ROWS: usize = 12;

fn entry(kind: &'static str, title: impl Into<String>, hint: &str, act: String) -> Suggestion {
    Suggestion { kind, title: title.into(), url: hint.into(), act }
}

fn matches(words: &[String], text: &str) -> bool {
    let text = plain(text);
    words.iter().all(|w| text.contains(w))
}

pub fn words(typed: &str) -> Vec<String> {
    typed.split_whitespace().map(plain).collect()
}

/// Onglets ouverts dont le titre ou l'adresse contient tous les mots.
pub fn tabs(open: &[TabInfo], typed: &str) -> Vec<Suggestion> {
    let words = words(typed);
    open.iter()
        .filter(|t| matches(&words, &format!("{} {}", t.title, t.url)))
        .map(|t| entry("tab", t.label(), crate::nav::short(&t.url), format!("onglet={}", t.id)))
        .collect()
}

/// Ce qui répond à la saisie, commandes en tête, puis ce qui commence par elle.
pub fn find(store: &Store, open: &[TabInfo], spaces: &[(u32, String)], typed: &str) -> Vec<Suggestion> {
    let words = words(typed);
    let config = &store.config;
    let mut out: Vec<Suggestion> = COMMANDS
        .iter()
        .filter(|(id, name, more)| matches(&words, &format!("{} {name} {more} {id}", tr(name))))
        .map(|(id, name, _)| entry("commande", tr(name), &keys::label(config, id), (*id).into()))
        .collect();
    let start = words.first().cloned().unwrap_or_default();
    // Le nom d'abord, les synonymes ensuite. Le tri est stable : l'ordre de la table tranche.
    out.sort_by_key(|s| (!plain(&s.title).starts_with(&start), !matches(&words, &s.title)));
    if words.is_empty() {
        out.truncate(ROWS);
        return out;
    }
    let mut add = |kind, hint: &str, title: &str, act: String| {
        if matches(&words, &format!("{hint} {title}")) {
            out.push(entry(kind, title, hint, act));
        }
    };
    for (id, name, _) in SECTIONS {
        add("gear", tr("Réglages"), tr(name), format!("rubrique={id}"));
    }
    for (id, name) in spaces {
        add("couches", tr("Espace"), name, format!("espace={id}"));
    }
    for engine in &config.engines {
        add("search", tr("Moteur de recherche"), &engine.name, format!("moteur={}", engine.id));
    }
    for theme in Theme::builtin().iter().chain(&config.custom_themes) {
        add("drop", tr("Thème"), &theme.name, format!("theme={}", theme.id));
    }
    for module in &modules::MODULES {
        add("module", tr("Apparence"), module.name, format!("module={}", module.id));
    }
    for home in &config.homes {
        add("home", tr("Page d’accueil"), &home.name, format!("page-choix={}", home.id));
    }
    out.extend(tabs(open, typed));
    for (n, tab) in store.session.closed.iter().enumerate().rev() {
        if matches(&words, &format!("{} {}", tab.title, tab.url)) {
            out.push(entry("history", &tab.title, tr("Onglet fermé"), format!("ferme={n}")));
        }
    }
    out.truncate(ROWS - 1);
    // Toujours une issue : les réglages ont leur propre recherche, bien plus fine.
    out.push(entry(
        "gear",
        tr("Chercher « {} » dans les réglages").replace("{}", typed.trim()),
        "",
        format!("reglage={}", typed.trim()),
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_reachable_without_accents() {
        let mut store = Store::load(std::path::Path::new("/inexistant"));
        store.session.closed.push(crate::store::Closed {
            url: "https://perdu.fr/".into(),
            title: "Page perdue".into(),
            ..Default::default()
        });
        let open =
            [TabInfo { id: 12, url: "https://crates.io/".into(), title: "Caisses".into(), ..Default::default() }];
        let spaces = [(3, "Travail".to_owned())];
        let first = |typed: &str| find(&store, &open, &spaces, typed)[0].act.clone();
        assert_eq!(first("reglages"), "page:settings");
        assert_eq!(first("incognito"), "prive");
        assert_eq!(first("inactifs"), "fermer-inactifs");
        assert_eq!(first("espace travail"), "espace=3");
        assert_eq!(first("theme papier"), "theme=papier");
        assert_eq!(first("caisses"), "onglet=12");
        assert_eq!(first("perdue"), "ferme=0");
        assert_eq!(first("confidentialite"), "rubrique=confidentialite");
        assert_eq!(first("zzz"), "reglage=zzz");
        assert_eq!(find(&store, &open, &spaces, "").len(), ROWS);
        assert!(find(&store, &open, &spaces, "e").len() <= ROWS);
    }
}
