//! Version de Chromium embarquée et son âge : un moteur qui n'est plus corrigé doit se voir.

use cef::sys;

pub const MAJOR: u32 = sys::CHROME_VERSION_MAJOR as u32;

/// Date de publication des moteurs livrés avec Ferrox. À compléter à chaque montée de version ;
/// un test échoue si la version compilée n'y est pas.
const RELEASES: [(u32, u64, &str); 2] =
    [(150, 1_790_121_600, "23 septembre 2026"), (158, 1_796_256_000, "3 décembre 2026")];

/// Dernière version de Chromium qui démarre sous macOS 12, close depuis.
const MONTEREY: u32 = 150;

/// Chrome corrige des failles toutes les une à deux semaines : au-delà de six, le retard compte.
const OLD: u64 = 45 * 86_400;

pub fn version() -> String {
    [sys::CHROME_VERSION_MAJOR, sys::CHROME_VERSION_MINOR, sys::CHROME_VERSION_BUILD, sys::CHROME_VERSION_PATCH]
        .map(|n| n.to_string())
        .join(".")
}

/// Avertissement à montrer, ou rien si le moteur est récent.
pub fn warning(now: u64) -> Option<String> {
    warning_for(MAJOR, now)
}

fn warning_for(major: u32, now: u64) -> Option<String> {
    let (_, when, date) = RELEASES.iter().find(|r| r.0 == major)?;
    if major == MONTEREY {
        return Some(format!(
            "Chromium {major} n’est plus corrigé depuis le {date} : des failles connues y restent ouvertes. \
             Évitez la banque et les sites inconnus dans ce navigateur."
        ));
    }
    (now > when + OLD).then(|| {
        format!(
            "Le moteur Chromium {major} date du {date}. Installez une version plus récente de Ferrox : \
             des failles ont été corrigées depuis."
        )
    })
}

/// Page publique de Google qui donne la version stable de Chrome. Interrogée sur demande seulement.
pub const LATEST: &str =
    "https://versionhistory.googleapis.com/v1/chrome/platforms/win/channels/stable/versions?pageSize=1";

/// Compare la réponse de [`LATEST`] au moteur embarqué.
pub fn compare(answer: &[u8]) -> String {
    let found: serde_json::Value = serde_json::from_slice(answer).unwrap_or_default();
    let latest = found["versions"][0]["version"].as_str().unwrap_or_default();
    let Some(major) = latest.split('.').next().and_then(|m| m.parse::<u32>().ok()) else {
        return "Version actuelle de Chrome introuvable : vérifiez la connexion.".into();
    };
    match major.saturating_sub(MAJOR) {
        0 => format!("À jour : Chrome en est à la version {latest}."),
        // CEF publie une version majeure sur deux, quelques semaines après Chrome.
        1..=2 => format!("Chrome en est à la version {latest}. L’écart est normal : CEF suit avec quelques semaines."),
        gap => {
            format!("En retard de {gap} versions sur Chrome ({latest}). Installez une version plus récente de Ferrox.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_engine_is_announced() {
        let (_, when, _) = RELEASES.iter().find(|r| r.0 == MAJOR).expect("version compilée absente de RELEASES");
        assert_eq!(warning_for(158, when + 86_400), None);
        assert!(warning_for(158, when + 60 * 86_400).unwrap().contains("158"));
        assert!(warning_for(MONTEREY, 0).unwrap().contains("n’est plus corrigé"));
    }

    #[test]
    fn versions_are_compared_and_errors_said() {
        let answer = |v: u32| format!(r#"{{"versions":[{{"version":"{v}.0.1.2"}}]}}"#).into_bytes();
        assert!(compare(&answer(MAJOR)).starts_with("À jour"));
        assert!(compare(&answer(MAJOR + 2)).contains("normal"));
        assert!(compare(&answer(MAJOR + 5)).contains("retard de 5"));
        assert!(compare(b"").contains("introuvable"));
    }
}
