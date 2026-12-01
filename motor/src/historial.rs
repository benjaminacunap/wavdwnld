//! Historial de descargas guardado como JSON.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entrada {
    pub id: String,
    pub titulo: String,
    pub artista: String,
    pub ruta: String,
    pub formato: String,
    pub url: String,
    pub portada: Option<String>,
    /// Segundos desde 1970.
    pub fecha: u64,
}

const MAXIMO: usize = 1000;

pub fn cargar(archivo: &Path) -> Vec<Entrada> {
    std::fs::read(archivo)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn guardar(archivo: &Path, lista: &[Entrada]) -> Result<(), String> {
    if let Some(dir) = archivo.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = archivo.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(lista).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, archivo).map_err(|e| e.to_string())
}

pub fn agregar(archivo: &Path, e: Entrada) -> Result<Vec<Entrada>, String> {
    let mut lista = cargar(archivo);
    lista.insert(0, e);
    lista.truncate(MAXIMO);
    guardar(archivo, &lista)?;
    Ok(lista)
}

pub fn quitar(archivo: &Path, id: &str) -> Result<Vec<Entrada>, String> {
    let mut lista = cargar(archivo);
    lista.retain(|e| e.id != id);
    guardar(archivo, &lista)?;
    Ok(lista)
}
