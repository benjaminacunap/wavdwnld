//! Búsqueda en SoundCloud y elección automática de la mejor coincidencia.

use crate::herramientas::Herramientas;
use crate::meta;
use crate::sondeo::explicar_error;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize)]
pub struct Encontrado {
    pub url: String,
    pub titulo: String,
    pub artista: String,
    pub subido_por: String,
    pub duracion: Option<f64>,
    pub portada: Option<String>,
    pub reproducciones: Option<u64>,
    /// 0..1: qué tanto se parece a lo que se buscó.
    pub puntaje: f64,
}

/// Desde este puntaje se elige sola en el modo lista.
pub const PUNTAJE_SEGURO: f64 = 0.62;

/// Quita numeración, horas y viñetas de una línea de tracklist:
/// «03. Artista - Tema», «[01:12:30] Artista – Tema», «• Artista - Tema».
pub fn limpiar_linea(linea: &str) -> String {
    let mut s = linea.trim().to_string();
    loop {
        let antes = s.clone();
        let t = s.trim_start();
        // [01:12] o 01:12:30 al inicio
        let t = t.trim_start_matches('[');
        let digitos: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == ':' || *c == '.').collect();
        if !digitos.is_empty() {
            let resto = &t[digitos.len()..];
            let es_hora = digitos.contains(':');
            let es_numero = digitos.trim_end_matches('.').chars().all(|c| c.is_ascii_digit()) && digitos.len() <= 4;
            let siguiente = resto.chars().next();
            // «03.», «12)», «7 - …» son numeración; «2 Unlimited» o «808 State» no.
            let numeracion = es_numero
                && (digitos.ends_with('.')
                    || matches!(siguiente, Some(')') | Some(']'))
                    || resto.starts_with(" - ")
                    || resto.starts_with(" – "));
            let hora = es_hora && matches!(siguiente, Some(' ') | Some(']') | Some('-') | Some('–') | None);
            if numeracion || hora {
                s = resto.trim_start_matches([']', ')', '.', '-', '–', ' ']).to_string();
            }
        }
        let t = s.trim_start();
        if let Some(r) = t.strip_prefix(['•', '*', '-', '–', '·', '>']) {
            s = r.trim_start().to_string();
        }
        if s == antes {
            break;
        }
    }
    s.trim().to_string()
}

fn sin_tildes(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        c => c,
    }
}

const RELLENO: &[&str] = &[
    "official", "audio", "video", "free", "download", "premiere", "out", "now", "feat", "ft", "featuring",
    "the", "and", "y", "x", "vs", "original", "mix", "extended",
];

/// Palabras que cambian qué versión es; si no se pidieron, restan.
const VERSIONES: &[&str] = &[
    "remix", "edit", "bootleg", "rework", "vip", "cover", "live", "acapella", "instrumental", "dub",
    "sped", "slowed", "nightcore", "flip", "mashup",
];

fn palabras(texto: &str) -> Vec<String> {
    let limpio: String = texto
        .to_lowercase()
        .chars()
        .map(sin_tildes)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    limpio.split_whitespace().map(String::from).collect()
}

fn significativas(texto: &str) -> HashSet<String> {
    palabras(texto).into_iter().filter(|p| !RELLENO.contains(&p.as_str())).collect()
}

pub fn puntaje(consulta: &str, e: &Encontrado) -> f64 {
    let q = significativas(consulta);
    if q.is_empty() {
        return 0.0;
    }
    let candidato = format!("{} {} {}", e.artista, e.titulo, e.subido_por);
    let c = significativas(&candidato);
    let principal = significativas(&format!("{} {}", e.artista, e.titulo));

    let comunes = q.intersection(&c).count() as f64;
    let cobertura = comunes / q.len() as f64;
    let precision = if principal.is_empty() {
        0.0
    } else {
        q.intersection(&principal).count() as f64 / principal.len() as f64
    };

    let pedidas: HashSet<String> = palabras(consulta).into_iter().collect();
    let todas: HashSet<String> = palabras(&candidato).into_iter().collect();
    let mut castigo = 0.0;
    for v in VERSIONES {
        if todas.contains(*v) && !pedidas.contains(*v) {
            castigo += 0.15;
        }
    }
    // Sets de DJ o mixes largos cuando se buscaba un tema.
    let pide_set = ["set", "mix", "live", "podcast", "session"].iter().any(|p| pedidas.contains(*p));
    if !pide_set && e.duracion.unwrap_or(0.0) > 15.0 * 60.0 {
        castigo += 0.3;
    }
    let popular = e.reproducciones.map(|v| ((v as f64 + 1.0).log10() / 7.0).min(1.0) * 0.08).unwrap_or(0.0);

    (0.75 * cobertura + 0.17 * precision + popular - castigo).clamp(0.0, 1.0)
}

fn portada(entrada: &Value) -> Option<String> {
    if let Some(t) = entrada.get("thumbnail").and_then(|v| v.as_str()) {
        return Some(t.to_string());
    }
    let lista = entrada.get("thumbnails")?.as_array()?;
    // Preferir ~500 px: se ve bien y carga rápido.
    let mut mejor: Option<(&Value, i64)> = None;
    for t in lista {
        let id = t.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let ancho = t.get("width").and_then(|v| v.as_i64()).unwrap_or(match id {
            "t500x500" => 500,
            "crop" => 400,
            "t300x300" => 300,
            "large" => 100,
            "original" => 2000,
            _ => 0,
        });
        let distancia = (ancho - 500).abs();
        if mejor.map(|(_, d)| distancia < d).unwrap_or(true) {
            mejor = Some((t, distancia));
        }
    }
    mejor.and_then(|(t, _)| t.get("url")?.as_str().map(String::from))
}

pub fn desde_json(consulta: &str, info: &Value) -> Vec<Encontrado> {
    let mut vistos = HashSet::new();
    let mut lista = vec![];
    for e in info.get("entries").and_then(|v| v.as_array()).into_iter().flatten() {
        let url = e
            .get("webpage_url")
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("http"))
            .or_else(|| e.get("url").and_then(|v| v.as_str()));
        let Some(url) = url.map(String::from) else { continue };
        if !vistos.insert(url.clone()) {
            continue;
        }
        let m = meta::desde_info(e);
        let mut r = Encontrado {
            url,
            titulo: m.titulo,
            artista: m.artista,
            subido_por: e.get("uploader").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            duracion: e.get("duration").and_then(|v| v.as_f64()),
            portada: portada(e),
            reproducciones: e.get("view_count").and_then(|v| v.as_u64()),
            puntaje: 0.0,
        };
        r.puntaje = puntaje(consulta, &r);
        lista.push(r);
    }
    lista
}

/// Busca en SoundCloud. Devuelve los resultados en el orden del sitio, cada uno con su puntaje.
pub async fn buscar(h: &Herramientas, consulta: &str, cuantos: u32) -> Result<Vec<Encontrado>, String> {
    let consulta = limpiar_linea(consulta);
    if consulta.is_empty() {
        return Ok(vec![]);
    }
    let out = h
        .ytdlp()
        .args(["-J", "--flat-playlist", "--no-warnings"])
        .arg(format!("scsearch{}:{}", cuantos.clamp(1, 30), consulta))
        .output()
        .await
        .map_err(|e| format!("No pude ejecutar yt-dlp: {e}"))?;
    if !out.status.success() {
        return Err(explicar_error(&String::from_utf8_lossy(&out.stderr)).1);
    }
    let info: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("Respuesta inesperada de yt-dlp: {e}"))?;
    Ok(desde_json(&consulta, &info))
}

/// Índice del mejor resultado (el de mayor puntaje; en empate, el que SoundCloud puso primero).
pub fn mejor(lista: &[Encontrado]) -> Option<usize> {
    let mut idx: Option<usize> = None;
    for (i, r) in lista.iter().enumerate() {
        if idx.map(|j| r.puntaje > lista[j].puntaje + 1e-9).unwrap_or(true) {
            idx = Some(i);
        }
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn limpia_tracklists() {
        assert_eq!(limpiar_linea("03. Mochakk - Da Fonk"), "Mochakk - Da Fonk");
        assert_eq!(limpiar_linea("[01:12:30] Bicep – Glue"), "Bicep – Glue");
        assert_eq!(limpiar_linea("12) Fisher - Losing It"), "Fisher - Losing It");
        assert_eq!(limpiar_linea("• Chris Lake - Turn Off The Lights"), "Chris Lake - Turn Off The Lights");
        assert_eq!(limpiar_linea("00:00 - CamelPhat - Cola"), "CamelPhat - Cola");
        // No debe comerse títulos que empiezan con número.
        assert_eq!(limpiar_linea("2 Unlimited - Get Ready"), "2 Unlimited - Get Ready");
        assert_eq!(limpiar_linea("808 State - Pacific"), "808 State - Pacific");
    }

    fn r(artista: &str, titulo: &str, dur: f64, vistas: u64) -> Encontrado {
        Encontrado {
            url: format!("https://soundcloud.com/{artista}/{titulo}"),
            titulo: titulo.into(),
            artista: artista.into(),
            subido_por: artista.into(),
            duracion: Some(dur),
            portada: None,
            reproducciones: Some(vistas),
            puntaje: 0.0,
        }
    }

    #[test]
    fn prefiere_el_original() {
        let q = "Mochakk - Da Fonk";
        let mut lista = vec![
            r("Someone", "Mochakk - Da Fonk (Someone Remix)", 300.0, 900_000),
            r("Mochakk", "Da Fonk feat. Joni", 260.0, 50_000),
            r("Mochakk", "Live @ Boiler Room", 3600.0, 2_000_000),
        ];
        for e in &mut lista {
            e.puntaje = puntaje(q, e);
        }
        assert_eq!(mejor(&lista), Some(1));
        assert!(lista[1].puntaje >= PUNTAJE_SEGURO, "{}", lista[1].puntaje);
    }

    #[test]
    fn respeta_remix_pedido() {
        let q = "Da Fonk Someone Remix";
        let mut lista = vec![r("Mochakk", "Da Fonk", 260.0, 50_000), r("Someone", "Da Fonk (Someone Remix)", 300.0, 900)];
        for e in &mut lista {
            e.puntaje = puntaje(q, e);
        }
        assert_eq!(mejor(&lista), Some(1));
    }

    #[test]
    fn nada_parecido_no_es_seguro() {
        let e = r("Otro", "Cualquier cosa", 200.0, 10);
        assert!(puntaje("Bicep - Glue", &e) < PUNTAJE_SEGURO);
    }

    #[test]
    fn lee_resultados() {
        let info = json!({"entries": [
            {"url": "https://api.soundcloud.com/tracks/1", "webpage_url": "https://soundcloud.com/bicep/glue",
             "title": "Glue", "uploader": "Bicep", "duration": 269.0, "view_count": 1000,
             "thumbnails": [{"id": "t500x500", "url": "https://i1.sndcdn.com/a-t500x500.jpg"},
                            {"id": "original", "url": "https://i1.sndcdn.com/a-original.jpg"}]}
        ]});
        let l = desde_json("bicep glue", &info);
        assert_eq!(l[0].url, "https://soundcloud.com/bicep/glue");
        assert_eq!(l[0].portada.as_deref(), Some("https://i1.sndcdn.com/a-t500x500.jpg"));
        assert!(l[0].puntaje > PUNTAJE_SEGURO);
    }
}
