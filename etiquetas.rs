//! Portada y etiquetas (título, artista, álbum…) dentro del archivo final.

use crate::meta::Metadatos;
use image::{imageops::FilterType, ImageFormat};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::{Accessor, ItemKey};
use lofty::tag::{Tag, TagType};
use std::io::Cursor;
use std::path::Path;

/// Recorta al centro a formato cuadrado, máximo 1000 px, y lo deja en JPG.
pub fn preparar_portada(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let lado = img.width().min(img.height());
    let x = (img.width() - lado) / 2;
    let y = (img.height() - lado) / 2;
    let mut img = img.crop_imm(x, y, lado, lado);
    if lado > 1000 {
        img = img.resize_exact(1000, 1000, FilterType::Lanczos3);
    }
    let mut out = Cursor::new(Vec::new());
    img.to_rgb8().write_to(&mut out, ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}

pub async fn bajar_portada(url: &str) -> Option<Vec<u8>> {
    let cliente = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 WAVDWNLD")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .ok()?;
    let bytes = cliente.get(url).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    tokio::task::spawn_blocking(move || preparar_portada(&bytes)).await.ok()?
}

fn llenar(tag: &mut Tag, m: &Metadatos, portada: Option<&[u8]>) {
    tag.set_title(m.titulo.clone());
    tag.set_artist(m.artista.clone());
    if !m.album.is_empty() {
        tag.set_album(m.album.clone());
    }
    if !m.artista_album.is_empty() {
        tag.insert_text(ItemKey::AlbumArtist, m.artista_album.clone());
    }
    if !m.anio.is_empty() {
        tag.insert_text(ItemKey::RecordingDate, m.anio.clone());
    }
    if !m.genero.is_empty() {
        tag.set_genre(m.genero.clone());
    }
    if let Ok(n) = m.pista.parse::<u32>() {
        tag.set_track(n);
    }
    if !m.url.is_empty() {
        tag.set_comment(m.url.clone());
    }
    if let Some(img) = portada {
        if tag.tag_type() != TagType::RiffInfo && tag.tag_type() != TagType::AiffText {
            tag.push_picture(
                Picture::unchecked(img.to_vec())
                    .pic_type(PictureType::CoverFront)
                    .mime_type(MimeType::Jpeg)
                    .build(),
            );
        }
    }
}

pub fn escribir(ruta: &Path, m: &Metadatos, portada: Option<&[u8]>) -> Result<(), String> {
    let mut archivo = lofty::read_from_path(ruta).map_err(|e| format!("No pude abrir el audio: {e}"))?;
    let tipos: Vec<TagType> = match archivo.file_type() {
        // WAV: ID3 (lo leen rekordbox, Serato, etc.) + INFO (lo lee el Explorador de Windows).
        FileType::Wav => vec![TagType::Id3v2, TagType::RiffInfo],
        FileType::Aiff => vec![TagType::Id3v2],
        otro => vec![otro.primary_tag_type()],
    };
    for t in tipos {
        archivo.remove(t);
        let mut tag = Tag::new(t);
        llenar(&mut tag, m, portada);
        archivo.insert_tag(tag);
    }
    archivo
        .save_to_path(ruta, WriteOptions::default().use_id3v23(true))
        .map_err(|e| format!("No pude guardar las etiquetas: {e}"))
}
