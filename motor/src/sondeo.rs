//! Lee un link sin descargar: datos de la canción, DRM, vistas previas y playlists.

use crate::herramientas::Herramientas;
use crate::meta::{self, Metadatos};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Estado {
    /// Se puede descargar.
    Lista,
    /// Protegida con DRM: no se descarga.
    Drm,
    /// SoundCloud Go+: solo hay 30 segundos de vista previa.
    VistaPrevia,
    EnVivo,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pista {
    pub url: String,
    pub sitio: String,
    pub duracion: Option<f64>,
    pub portada: Option<String>,
    pub estado: Estado,
    pub mensaje: Option<String>,
    pub meta: Metadatos,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Sondeo {
    Pista(Pista),
    Playlist { titulo: String, urls: Vec<String> },
}

pub fn es_youtube(url: &str) -> bool {
    let u = url.to_lowercase();
    u.contains("youtube.com/") || u.contains("youtu.be/") || u.contains("music.youtube.com")
}

/// Traduce los errores de yt-dlp a algo entendible.
pub fn explicar_error(stderr: &str) -> (Estado, String) {
    let linea = stderr
        .lines()
        .rev()
        .find(|l| l.contains("ERROR"))
        .unwrap_or(stderr.lines().last().unwrap_or("Error desconocido"))
        .replace("ERROR: ", "");
    let b = linea.to_lowercase();
    let msg = if b.contains("drm") {
        return (Estado::Drm, "Protegida con DRM. No se descarga.".into());
    } else if b.contains("geo") && (b.contains("restrict") || b.contains("country")) {
        "No está disponible en tu país.".into()
    } else if b.contains("private") {
        "Es privada.".into()
    } else if b.contains("unsupported url") {
        "Ese link no es de un sitio compatible.".into()
    } else if b.contains("404") || b.contains("not found") {
        "No se encontró (link roto o borrado).".into()
    } else if b.contains("sign in") || b.contains("login") || b.contains("cookies") {
        "El sitio exige iniciar sesión para esta canción.".into()
    } else if b.contains("unable to download") || b.contains("connection") || b.contains("timed out") {
        "No hay conexión con el sitio. Revisa tu internet.".into()
    } else {
        let mut s = linea.trim().to_string();
        if s.chars().count() > 220 {
            s = s.chars().take(220).collect::<String>() + "…";
        }
        s
    };
    (Estado::Error, msg)
}

pub fn pista_desde_info(info: &Value, url: &str) -> Pista {
    let formatos = info.get("formats").and_then(|f| f.as_array()).cloned().unwrap_or_default();
    let con_drm = formatos
        .iter()
        .any(|f| f.get("has_drm").map(|d| d == &Value::Bool(true)).unwrap_or(false));
    let solo_preview = !formatos.is_empty()
        && formatos.iter().all(|f| {
            f.get("format_id").and_then(|v| v.as_str()).map(|s| s.contains("preview")).unwrap_or(false)
        });
    let en_vivo = info.get("is_live").and_then(|v| v.as_bool()).unwrap_or(false);

    let (estado, mensaje) = if con_drm {
        (Estado::Drm, Some("Protegida con DRM. No se descarga.".into()))
    } else if solo_preview {
        (Estado::VistaPrevia, Some("Solo hay una vista previa de 30 s (SoundCloud Go+).".into()))
    } else if en_vivo {
        (Estado::EnVivo, Some("Es una transmisión en vivo.".into()))
    } else {
        (Estado::Lista, None)
    };

    Pista {
        url: info
            .get("webpage_url")
            .and_then(|v| v.as_str())
            .unwrap_or(url)
            .to_string(),
        sitio: info
            .get("extractor_key")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        duracion: info.get("duration").and_then(|v| v.as_f64()),
        portada: info.get("thumbnail").and_then(|v| v.as_str()).map(String::from),
        estado,
        mensaje,
        meta: meta::desde_info(info),
    }
}

fn urls_de_playlist(info: &Value) -> Vec<String> {
    let mut urls = vec![];
    for e in info.get("entries").and_then(|v| v.as_array()).into_iter().flatten() {
        let url = e
            .get("url")
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("http"))
            .or_else(|| e.get("webpage_url").and_then(|v| v.as_str()))
            .map(String::from)
            .or_else(|| {
                let id = e.get("id")?.as_str()?;
                (e.get("ie_key").and_then(|v| v.as_str()) == Some("Youtube"))
                    .then(|| format!("https://www.youtube.com/watch?v={id}"))
            });
        if let Some(u) = url {
            if !urls.contains(&u) {
                urls.push(u);
            }
        }
    }
    urls
}

pub async fn sondear(h: &Herramientas, url: &str) -> Sondeo {
    let salida = h
        .ytdlp()
        .args(["-J", "--flat-playlist", "--no-playlist", "--no-warnings"])
        .arg(url)
        .output()
        .await;
    let error = |estado: Estado, msg: String| {
        Sondeo::Pista(Pista {
            url: url.to_string(),
            sitio: String::new(),
            duracion: None,
            portada: None,
            estado,
            mensaje: Some(msg),
            meta: Metadatos { titulo: url.to_string(), ..Default::default() },
        })
    };
    let out = match salida {
        Ok(o) => o,
        Err(e) => return error(Estado::Error, format!("No pude ejecutar yt-dlp: {e}")),
    };
    if !out.status.success() {
        let (estado, msg) = explicar_error(&String::from_utf8_lossy(&out.stderr));
        return error(estado, msg);
    }
    let info: Value = match serde_json::from_slice(&out.stdout) {
        Ok(v) => v,
        Err(e) => return error(Estado::Error, format!("Respuesta inesperada de yt-dlp: {e}")),
    };
    match info.get("_type").and_then(|v| v.as_str()) {
        Some("playlist") | Some("multi_video") => Sondeo::Playlist {
            titulo: info.get("title").and_then(|v| v.as_str()).unwrap_or("Playlist").to_string(),
            urls: urls_de_playlist(&info),
        },
        _ => Sondeo::Pista(pista_desde_info(&info, url)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detecta_drm_y_preview() {
        let drm = pista_desde_info(&json!({"title":"a","formats":[{"format_id":"x","has_drm":true}]}), "u");
        assert_eq!(drm.estado, Estado::Drm);
        let maybe = pista_desde_info(&json!({"title":"a","formats":[{"format_id":"x","has_drm":"maybe"}]}), "u");
        assert_eq!(maybe.estado, Estado::Lista);
        let pv = pista_desde_info(&json!({"title":"a","formats":[{"format_id":"hls_mp3_preview"}]}), "u");
        assert_eq!(pv.estado, Estado::VistaPrevia);
        let mezcla = pista_desde_info(&json!({"title":"a","formats":[{"format_id":"hls_mp3_preview"},{"format_id":"hls_opus"}]}), "u");
        assert_eq!(mezcla.estado, Estado::Lista);
    }

    #[test]
    fn errores() {
        assert_eq!(explicar_error("ERROR: [soundcloud] 1: This video is DRM protected").0, Estado::Drm);
        assert_eq!(explicar_error("ERROR: Unsupported URL: x").1, "Ese link no es de un sitio compatible.");
    }

    #[test]
    fn playlist() {
        let urls = urls_de_playlist(&json!({"entries":[
            {"url":"https://soundcloud.com/a/b"},
            {"id":"abc","ie_key":"Youtube","url":"abc"},
            {"url":"https://soundcloud.com/a/b"}]}));
        assert_eq!(urls, vec!["https://soundcloud.com/a/b", "https://www.youtube.com/watch?v=abc"]);
    }
}
