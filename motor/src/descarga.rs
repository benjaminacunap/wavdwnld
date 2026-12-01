//! Descarga → conversión → etiquetas. Avisa el progreso y se puede cancelar.

use crate::etiquetas;
use crate::herramientas::Herramientas;
use crate::meta::{self, Metadatos};
use crate::salida::{self, Salida};
use crate::sondeo::{explicar_error, Estado};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trabajo {
    pub id: String,
    pub url: String,
    pub meta: Metadatos,
    pub portada: Option<String>,
    pub duracion: Option<f64>,
    pub salida: Salida,
    pub carpeta: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Etapa {
    Esperando,
    Descargando,
    Convirtiendo,
    Etiquetando,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progreso {
    pub id: String,
    pub etapa: Etapa,
    /// 0..1, o None si no se sabe.
    pub avance: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Resultado {
    pub id: String,
    pub ruta: PathBuf,
    pub con_portada: bool,
    pub aviso: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Fallo {
    pub id: String,
    pub estado: Estado,
    pub mensaje: String,
}

fn ruta_libre(carpeta: &Path, nombre: &str, ext: &str) -> PathBuf {
    let mut r = carpeta.join(format!("{nombre}.{ext}"));
    let mut n = 2;
    while r.exists() {
        r = carpeta.join(format!("{nombre} ({n}).{ext}"));
        n += 1;
    }
    r
}

fn num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Lee líneas de un proceso hasta que termine o se cancele. Devuelve (éxito, stderr).
async fn correr(
    mut cmd: tokio::process::Command,
    cancel: &CancellationToken,
    mut linea: impl FnMut(&str),
) -> Result<(bool, String), String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut hijo = cmd.spawn().map_err(|e| format!("No pude iniciar el proceso: {e}"))?;
    // Se lee por bytes: una línea con caracteres inválidos no debe cortar la lectura.
    let mut out = BufReader::new(hijo.stdout.take().unwrap()).split(b'\n');
    let mut err = BufReader::new(hijo.stderr.take().unwrap()).split(b'\n');
    let mut texto_err = String::new();
    let (mut fin_out, mut fin_err) = (false, false);
    while !(fin_out && fin_err) {
        tokio::select! {
            _ = cancel.cancelled() => {
                let _ = hijo.kill().await;
                return Err("Cancelada".into());
            }
            l = out.next_segment(), if !fin_out => match l {
                Ok(Some(b)) => linea(String::from_utf8_lossy(&b).trim_end_matches('\r')),
                _ => fin_out = true,
            },
            l = err.next_segment(), if !fin_err => match l {
                Ok(Some(b)) => {
                    let l = String::from_utf8_lossy(&b);
                    let l = l.trim_end_matches('\r');
                    linea(l);
                    texto_err.push_str(&l);
                    texto_err.push('\n');
                }
                _ => fin_err = true,
            },
        }
    }
    let estado = hijo.wait().await.map_err(|e| e.to_string())?;
    Ok((estado.success(), texto_err))
}

pub async fn descargar(
    h: &Herramientas,
    t: &Trabajo,
    temporal: &Path,
    cancel: CancellationToken,
    avisar: impl Fn(Progreso) + Send + Sync,
) -> Result<Resultado, Fallo> {
    let fallo = |estado: Estado, mensaje: String| Fallo { id: t.id.clone(), estado, mensaje };
    let progreso = |etapa: Etapa, avance: Option<f64>| avisar(Progreso { id: t.id.clone(), etapa, avance });

    let tmp = temporal.join(&t.id);
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    tokio::fs::create_dir_all(&tmp).await.map_err(|e| fallo(Estado::Error, e.to_string()))?;
    let limpiar = || {
        let tmp = tmp.clone();
        async move {
            let _ = tokio::fs::remove_dir_all(&tmp).await;
        }
    };

    // La portada se baja en paralelo con el audio.
    let portada = {
        let url = t.portada.clone();
        tokio::spawn(async move {
            match url {
                Some(u) => etiquetas::bajar_portada(&u).await,
                None => None,
            }
        })
    };

    // 1) Descargar el mejor audio disponible, sin DRM.
    progreso(Etapa::Descargando, Some(0.0));
    let mut cmd = h.ytdlp();
    cmd.args([
        "-f",
        "bestaudio/best",
        "--no-playlist",
        "--no-mtime",
        "--retries",
        "5",
        "--fragment-retries",
        "10",
        "--newline",
        "--progress",
        "--progress-template",
        "download:@@P|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.fragment_index)s|%(progress.fragment_count)s",
        "-O",
        "after_move:@@F|%(acodec)s|%(filepath)s",
        "-o",
    ])
    .arg(tmp.join("audio.%(ext)s"))
    .arg(&t.url);

    let mut archivo: Option<(String, PathBuf)> = None;
    let (ok, err) = correr(cmd, &cancel, |l| {
        if let Some(p) = l.strip_prefix("@@P|") {
            let c: Vec<&str> = p.split('|').collect();
            let hecho = c.first().and_then(|v| num(v));
            let total = c.get(1).and_then(|v| num(v)).or_else(|| c.get(2).and_then(|v| num(v)));
            let avance = match (hecho, total) {
                (Some(h), Some(t)) if t > 0.0 => Some(h / t),
                _ => match (c.get(3).and_then(|v| num(v)), c.get(4).and_then(|v| num(v))) {
                    (Some(i), Some(n)) if n > 0.0 => Some(i / n),
                    _ => None,
                },
            };
            if let Some(a) = avance {
                progreso(Etapa::Descargando, Some(a.clamp(0.0, 1.0)));
            }
        } else if let Some(f) = l.strip_prefix("@@F|") {
            if let Some((codec, ruta)) = f.split_once('|') {
                archivo = Some((codec.to_string(), PathBuf::from(ruta)));
            }
        }
    })
    .await
    .map_err(|e| fallo(Estado::Error, e))?;

    if cancel.is_cancelled() {
        limpiar().await;
        return Err(fallo(Estado::Error, "Cancelada".into()));
    }
    if !ok {
        limpiar().await;
        let (estado, msg) = explicar_error(&err);
        return Err(fallo(estado, msg));
    }
    let (codec, origen) = match archivo {
        Some(a) if a.1.exists() => a,
        _ => {
            // Respaldo: buscar el archivo en la carpeta temporal.
            let mut encontrado = None;
            if let Ok(mut rd) = tokio::fs::read_dir(&tmp).await {
                while let Ok(Some(e)) = rd.next_entry().await {
                    let p = e.path();
                    if p.file_stem().map(|s| s == "audio").unwrap_or(false) {
                        encontrado = Some((String::new(), p));
                    }
                }
            }
            match encontrado {
                Some(a) => a,
                None => {
                    limpiar().await;
                    return Err(fallo(Estado::Error, "yt-dlp terminó pero no dejó el archivo.".into()));
                }
            }
        }
    };

    // 2) Convertir al formato y calidad elegidos.
    progreso(Etapa::Convirtiendo, Some(0.0));
    let ext_origen = origen.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let ext = salida::extension(&t.salida, &codec, &ext_origen);
    if let Err(e) = tokio::fs::create_dir_all(&t.carpeta).await {
        limpiar().await;
        return Err(fallo(Estado::Error, format!("No pude crear la carpeta de destino: {e}")));
    }
    let convertido = tmp.join(format!("final.{ext}"));
    let mut cmd = h.comando(&h.ffmpeg);
    cmd.args(salida::args_ffmpeg(&origen, &convertido, &t.salida));
    let duracion = t.duracion.unwrap_or(0.0);
    let (ok, err) = correr(cmd, &cancel, |l| {
        if let Some(us) = l.strip_prefix("out_time_us=").or_else(|| l.strip_prefix("out_time_ms=")) {
            if let (Some(v), true) = (num(us), duracion > 0.0) {
                progreso(Etapa::Convirtiendo, Some((v / 1_000_000.0 / duracion).clamp(0.0, 1.0)));
            }
        }
    })
    .await
    .map_err(|e| fallo(Estado::Error, e))?;
    if !ok || !convertido.exists() {
        limpiar().await;
        let detalle = err.lines().last().unwrap_or("").to_string();
        return Err(fallo(Estado::Error, format!("Falló la conversión con ffmpeg. {detalle}")));
    }

    // 3) Etiquetas y portada.
    progreso(Etapa::Etiquetando, None);
    let portada = portada.await.ok().flatten();
    let aviso = {
        let (ruta, m, p) = (convertido.clone(), t.meta.clone(), portada.clone());
        match tokio::task::spawn_blocking(move || etiquetas::escribir(&ruta, &m, p.as_deref())).await {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e),
            Err(e) => Some(e.to_string()),
        }
    };

    // 4) Mover a la carpeta final con «Artista - Título».
    let destino = ruta_libre(&t.carpeta, &meta::nombre_archivo(&t.meta), &ext);
    if tokio::fs::rename(&convertido, &destino).await.is_err() {
        // Otra unidad de disco: copiar y borrar.
        if let Err(e) = tokio::fs::copy(&convertido, &destino).await {
            limpiar().await;
            return Err(fallo(Estado::Error, format!("No pude guardar el archivo: {e}")));
        }
    }
    limpiar().await;
    Ok(Resultado { id: t.id.clone(), ruta: destino, con_portada: portada.is_some(), aviso })
}
