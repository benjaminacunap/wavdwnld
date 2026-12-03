//! Decide título, artista, álbum, etc. a partir de lo que entrega yt-dlp.

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Metadatos {
    pub titulo: String,
    pub artista: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub artista_album: String,
    #[serde(default)]
    pub anio: String,
    #[serde(default)]
    pub genero: String,
    #[serde(default)]
    pub pista: String,
    #[serde(default)]
    pub url: String,
}

const SEPARADORES: [&str; 4] = [" - ", " – ", " — ", " -- "];

fn basura_titulo() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\s*[\(\[]\s*(official\s+(music\s+)?video|official\s+audio|official\s+lyric\s+video|lyric\s+video|lyrics?|audio|video\s+oficial|audio\s+oficial|visualizer|official\s+visualizer|hd|hq|4k)\s*[\)\]]",
        )
        .unwrap()
    })
}

/// Primer valor no vacío entre varias claves; las listas se unen con ", ".
fn primero(info: &Value, claves: &[&str]) -> Option<String> {
    for c in claves {
        match info.get(*c) {
            Some(Value::String(s)) if !s.trim().is_empty() => return Some(s.trim().to_string()),
            Some(Value::Array(a)) => {
                let partes: Vec<String> = a
                    .iter()
                    .filter_map(|v| match v {
                        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                        _ => None,
                    })
                    .collect();
                if !partes.is_empty() {
                    return Some(partes.join(", "));
                }
            }
            Some(Value::Number(n)) => return Some(n.to_string()),
            _ => {}
        }
    }
    None
}

pub fn desde_info(info: &Value) -> Metadatos {
    let mut titulo = primero(info, &["track", "title"]).unwrap_or_else(|| "Sin título".into());
    let mut artista = primero(info, &["artists", "artist", "creators", "creator"]);

    match &artista {
        None => {
            // Muy común en SoundCloud y YouTube: «Artista - Canción» en el título.
            for sep in SEPARADORES {
                if let Some((izq, der)) = titulo.split_once(sep) {
                    if !izq.trim().is_empty() && !der.trim().is_empty() {
                        artista = Some(izq.trim().to_string());
                        titulo = der.trim().to_string();
                    }
                    break;
                }
            }
        }
        Some(a) => {
            // El sitio informa el artista pero el título lo repite.
            for sep in SEPARADORES {
                let prefijo = format!("{a}{sep}");
                if titulo.to_lowercase().starts_with(&prefijo.to_lowercase()) {
                    let resto = titulo.get(prefijo.len()..).unwrap_or("").trim().to_string();
                    if !resto.is_empty() {
                        titulo = resto;
                        break;
                    }
                }
            }
        }
    }

    let mut artista = artista
        .or_else(|| primero(info, &["uploader", "channel"]))
        .unwrap_or_else(|| "Desconocido".into());
    if let Some(sin) = artista.strip_suffix(" - Topic") {
        artista = sin.trim().to_string();
    }
    let limpio = basura_titulo().replace_all(&titulo, "").trim().to_string();
    if !limpio.is_empty() {
        titulo = limpio;
    }

    let fecha = primero(info, &["release_date", "upload_date"]).unwrap_or_default();
    let anio = primero(info, &["release_year"])
        .or_else(|| (fecha.len() >= 4).then(|| fecha[..4].to_string()))
        .unwrap_or_default();

    Metadatos {
        titulo,
        artista,
        album: primero(info, &["album"]).unwrap_or_default(),
        artista_album: primero(info, &["album_artists", "album_artist"]).unwrap_or_default(),
        anio,
        genero: primero(info, &["genres", "genre"]).unwrap_or_default(),
        pista: primero(info, &["track_number"]).unwrap_or_default(),
        url: primero(info, &["webpage_url", "original_url"]).unwrap_or_default(),
    }
}

/// Nombre de archivo válido en Windows: «Artista - Título».
pub fn nombre_archivo(m: &Metadatos) -> String {
    let base = format!("{} - {}", m.artista.trim(), m.titulo.trim());
    let mut s: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 32 => '_',
            c => c,
        })
        .collect();
    if s.chars().count() > 150 {
        s = s.chars().take(150).collect();
    }
    let s = s.trim().trim_end_matches(['.', ' ']).to_string();
    let reservados = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "LPT1", "LPT2"];
    if s.is_empty() || reservados.contains(&s.to_uppercase().as_str()) {
        format!("pista_{s}")
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn separa_artista_del_titulo() {
        let m = desde_info(&json!({"title": "Bicep - Glue (Official Video)", "uploader": "Ninja Tune"}));
        assert_eq!((m.artista.as_str(), m.titulo.as_str()), ("Bicep", "Glue"));
    }

    #[test]
    fn quita_artista_repetido() {
        let m = desde_info(&json!({"title": "Mochakk - Da Fonk feat. Joni", "artists": ["Mochakk"], "uploader": "Nervous"}));
        assert_eq!((m.artista.as_str(), m.titulo.as_str()), ("Mochakk", "Da Fonk feat. Joni"));
    }

    #[test]
    fn canal_topic_y_anio() {
        let m = desde_info(&json!({"title": "One More Time", "uploader": "Daft Punk - Topic", "upload_date": "20010312", "genres": ["House"]}));
        assert_eq!(m.artista, "Daft Punk");
        assert_eq!(m.anio, "2001");
        assert_eq!(m.genero, "House");
    }

    #[test]
    fn nombre_seguro() {
        let m = Metadatos { artista: "AC/DC".into(), titulo: "What? Now:".into(), ..Default::default() };
        assert_eq!(nombre_archivo(&m), "AC_DC - What_ Now_");
    }
}
