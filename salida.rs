//! Formato y calidad del archivo final, y los argumentos de ffmpeg para lograrlo.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Formato {
    Wav,
    Aiff,
    Flac,
    Mp3,
    Original,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Salida {
    pub formato: Formato,
    /// MP3: "320" (CBR 320 kbps) o "v0" (VBR máxima calidad).
    #[serde(default = "mp3_por_defecto")]
    pub mp3: String,
    /// WAV/AIFF/FLAC: 16 o 24 bits.
    #[serde(default = "bits_por_defecto")]
    pub bits: u8,
    /// 44100, 48000 o 0 = igual que el original.
    #[serde(default = "frecuencia_por_defecto")]
    pub frecuencia: u32,
}

fn mp3_por_defecto() -> String {
    "320".into()
}
fn bits_por_defecto() -> u8 {
    16
}
fn frecuencia_por_defecto() -> u32 {
    44100
}

impl Default for Salida {
    fn default() -> Self {
        Self { formato: Formato::Wav, mp3: mp3_por_defecto(), bits: 16, frecuencia: 44100 }
    }
}

/// Extensión final. Para «Original» depende del códec que entregó el sitio.
pub fn extension(s: &Salida, codec: &str, ext_origen: &str) -> String {
    match s.formato {
        Formato::Wav => "wav".into(),
        Formato::Aiff => "aiff".into(),
        Formato::Flac => "flac".into(),
        Formato::Mp3 => "mp3".into(),
        Formato::Original => {
            let c = codec.to_lowercase();
            if c.starts_with("opus") {
                "opus".into()
            } else if c.starts_with("vorbis") {
                "ogg".into()
            } else if c.starts_with("mp4a") || c.starts_with("aac") {
                "m4a".into()
            } else if c.starts_with("mp3") {
                "mp3".into()
            } else if c.starts_with("flac") {
                "flac".into()
            } else {
                match ext_origen {
                    "webm" => "opus".into(),
                    "mp4" => "m4a".into(),
                    e if !e.is_empty() => e.into(),
                    _ => "m4a".into(),
                }
            }
        }
    }
}

pub fn args_ffmpeg(entrada: &Path, salida: &Path, s: &Salida) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1", "-i"]
        .iter()
        .map(OsString::from)
        .collect();
    a.push(entrada.into());
    for x in ["-map", "0:a:0", "-vn", "-map_metadata", "-1"] {
        a.push(x.into());
    }
    let mut push = |xs: &[&str]| xs.iter().for_each(|x| a.push(OsString::from(*x)));
    let frecuencia = s.frecuencia.to_string();
    let ar: &[&str] = if s.frecuencia > 0 { &["-ar", &frecuencia] } else { &[] };
    match s.formato {
        Formato::Wav => {
            push(&["-c:a", if s.bits == 24 { "pcm_s24le" } else { "pcm_s16le" }, "-ac", "2"]);
            push(ar);
            push(&["-f", "wav"]);
        }
        Formato::Aiff => {
            push(&["-c:a", if s.bits == 24 { "pcm_s24be" } else { "pcm_s16be" }, "-ac", "2"]);
            push(ar);
            push(&["-f", "aiff"]);
        }
        Formato::Flac => {
            push(&["-c:a", "flac", "-compression_level", "8", "-ac", "2"]);
            if s.bits == 24 {
                push(&["-sample_fmt", "s32", "-bits_per_raw_sample", "24"]);
            } else {
                push(&["-sample_fmt", "s16"]);
            }
            push(ar);
            push(&["-f", "flac"]);
        }
        Formato::Mp3 => {
            push(&["-c:a", "libmp3lame"]);
            if s.mp3 == "v0" {
                push(&["-q:a", "0"]);
            } else {
                push(&["-b:a", "320k"]);
            }
            push(ar);
            push(&["-id3v2_version", "3", "-write_xing", "1", "-f", "mp3"]);
        }
        Formato::Original => {
            push(&["-c:a", "copy"]);
            let ext = salida.extension().and_then(|e| e.to_str()).unwrap_or("");
            match ext {
                "opus" | "ogg" => push(&["-f", "ogg"]),
                "m4a" => push(&["-f", "ipod", "-movflags", "+faststart"]),
                _ => {}
            }
        }
    }
    a.push(salida.into());
    a
}
