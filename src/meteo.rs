//! Météo d'Open-Meteo (sans compte ni clé). Seuls le nom de la ville puis ses coordonnées sont envoyés, sans cookies.

use crate::nav::encode;
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weather {
    pub place: String,
    pub now: f64,
    pub feels: f64,
    pub code: i64,
    pub days: Vec<Day>,
    pub error: Option<String>,
    /// Heure du relevé (secondes Unix).
    pub at: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub date: String,
    pub code: i64,
    pub max: f64,
    pub min: f64,
}

pub fn city_url(city: &str) -> String {
    format!(
        "https://geocoding-api.open-meteo.com/v1/search?count=1&language={}&format=json&name={}",
        if crate::langue::english() { "en" } else { "fr" },
        encode(city)
    )
}

/// Réponse de la recherche de ville : son nom et l'adresse du relevé.
pub fn found(body: &[u8]) -> Result<(String, String), String> {
    let answer: Value = serde_json::from_slice(body).map_err(|_| "Réponse illisible.")?;
    let first = &answer["results"][0];
    let (Some(lat), Some(lon)) = (first["latitude"].as_f64(), first["longitude"].as_f64()) else {
        return Err(answer["reason"]
            .as_str()
            .map_or("Ville introuvable.".into(), |_| "Service saturé, réessayez plus tard.".into()));
    };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&timezone=auto&forecast_days=7\
         &current=temperature_2m,apparent_temperature,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min"
    );
    Ok((first["name"].as_str().unwrap_or_default().into(), url))
}

pub fn parse(place: &str, body: &[u8]) -> Weather {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    let current = &answer["current"];
    let Some(now) = current["temperature_2m"].as_f64() else {
        let error =
            if answer["error"] == true { "Service saturé, réessayez plus tard." } else { "Réponse illisible." };
        return Weather { error: Some(error.into()), ..Weather::default() };
    };
    let daily = &answer["daily"];
    let days = daily["time"].as_array().into_iter().flatten().enumerate().filter_map(|(n, date)| {
        Some(Day {
            date: date.as_str()?.into(),
            code: daily["weather_code"][n].as_i64()?,
            max: daily["temperature_2m_max"][n].as_f64()?,
            min: daily["temperature_2m_min"][n].as_f64()?,
        })
    });
    Weather {
        place: place.into(),
        now,
        feels: current["apparent_temperature"].as_f64().unwrap_or(now),
        code: current["weather_code"].as_i64().unwrap_or(-1),
        days: days.collect(),
        ..Weather::default()
    }
}

impl Weather {
    /// Icône et libellé d'un code météo de l'OMM.
    pub fn sky(&self, code: i64) -> (&'static str, &'static str) {
        match code {
            0 => ("soleil", "Ciel clair"),
            1 | 2 => ("eclaircie", "Quelques nuages"),
            3 => ("nuage", "Couvert"),
            45 | 48 => ("brume", "Brouillard"),
            51..=57 => ("pluie", "Bruine"),
            61..=67 => ("pluie", "Pluie"),
            71..=77 | 85 | 86 => ("neige", "Neige"),
            80..=82 => ("pluie", "Averses"),
            95..=99 => ("orage", "Orage"),
            _ => ("nuage", "Temps inconnu"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read() {
        let city = r#"{"results":[{"name":"Lyon","latitude":45.75,"longitude":4.85}]}"#;
        let (name, url) = found(city.as_bytes()).unwrap();
        assert!(name == "Lyon" && url.contains("latitude=45.75&longitude=4.85"));
        assert_eq!(found(b"{}"), Err("Ville introuvable.".into()));
        assert!(found(br#"{"error":true,"reason":"limit"}"#).unwrap_err().contains("saturé"));
        let body = r#"{"current":{"temperature_2m":-0.4,"apparent_temperature":-3,"weather_code":71},
            "daily":{"time":["2026-12-27","2026-12-28"],"weather_code":[71,null],"temperature_2m_max":[1,2],"temperature_2m_min":[-4,0]}}"#;
        let w = parse("Lyon", body.as_bytes());
        assert_eq!((w.now, w.days.len(), w.sky(w.code).0), (-0.4, 1, "neige"));
        assert!(parse("x", b"<html>").error.is_some());
    }
}
