//! Interface en anglais. Le code reste écrit en français ; `assets/en.txt` donne, ligne à ligne,
//! `français|anglais`, où `{}` remplace une valeur. Les pages sont traduites par `langue.js`,
//! ce qui sort du HTML (menus natifs, palette, boîtes de dialogue) par `tr`.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const TEXT: &str = include_str!("../assets/en.txt");
static ENGLISH: AtomicBool = AtomicBool::new(false);
static WORDS: LazyLock<HashMap<&str, &str>> =
    LazyLock::new(|| TEXT.lines().filter_map(|l| l.split_once('|')).collect());

pub fn set(language: &str) {
    ENGLISH.store(language == "en", Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Relaxed)
}

/// Texte anglais s'il existe et si l'interface est en anglais ; sinon le texte reçu.
pub fn tr(french: &str) -> &str {
    if english() { WORDS.get(french).copied().unwrap_or(french) } else { french }
}

/// Script à placer en tête d'une page ; vide en français.
pub fn script(language: &str) -> String {
    if language != "en" {
        return String::new();
    }
    let words = serde_json::to_string(TEXT).unwrap_or_default();
    format!("const DICO={words};{}", include_str!("../assets/langue.js"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_is_sound() {
        let mut seen = std::collections::HashSet::new();
        for line in TEXT.lines() {
            let (french, english) = line.split_once('|').expect(line);
            assert!(!french.is_empty() && !english.is_empty() && !english.contains('|'), "{line}");
            assert_eq!(french.matches("{}").count(), english.matches("{}").count(), "{line}");
            assert!(!english.contains(" :") && !english.contains('«'), "ponctuation française : {line}");
            assert!(!line.contains('<'), "{line}");
            assert!(seen.insert(french), "en double : {line}");
        }
    }
}
