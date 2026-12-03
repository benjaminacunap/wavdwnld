//! WAVDWNLD: conecta la interfaz con el motor.

use motor::busqueda;
use motor::descarga::{self, Fallo, Progreso, Resultado, Trabajo};
use motor::herramientas::{self, Herramientas};
use motor::historial::{self, Entrada};
use motor::salida::Salida;
use motor::sondeo::{self, Sondeo};
use motor::CancellationToken;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Semaphore;

/// Descargas simultáneas.
const SIMULTANEAS: usize = 2;
/// Cada cuánto se actualiza yt-dlp solo (segundos).
const ACTUALIZAR_CADA: u64 = 3 * 24 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Ajustes {
    carpeta: PathBuf,
    salida: Salida,
    #[serde(default)]
    ultima_actualizacion: u64,
}

struct Estado {
    datos: PathBuf,
    bin: PathBuf,
    temporal: PathBuf,
    ajustes: Mutex<Ajustes>,
    cupos: Arc<Semaphore>,
    cancelar: Mutex<HashMap<String, CancellationToken>>,
    instalando: tokio::sync::Mutex<()>,
}

impl Estado {
    fn herramientas(&self) -> Herramientas {
        Herramientas::en(&self.bin)
    }
    fn archivo_ajustes(&self) -> PathBuf {
        self.datos.join("ajustes.json")
    }
    fn archivo_historial(&self) -> PathBuf {
        self.datos.join("historial.json")
    }
    fn guardar_ajustes(&self) {
        let a = self.ajustes.lock().unwrap().clone();
        if let Ok(json) = serde_json::to_vec_pretty(&a) {
            let _ = std::fs::write(self.archivo_ajustes(), json);
        }
    }
}

fn ahora() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Serialize)]
struct Inicio {
    ajustes: Ajustes,
    faltan: Vec<&'static str>,
    historial: Vec<Entrada>,
    version: String,
}

#[tauri::command]
fn inicio(app: AppHandle, estado: State<'_, Estado>) -> Inicio {
    Inicio {
        ajustes: estado.ajustes.lock().unwrap().clone(),
        faltan: estado.herramientas().faltantes(),
        historial: historial::cargar(&estado.archivo_historial()),
        version: app.package_info().version.to_string(),
    }
}

#[derive(Clone, Serialize)]
struct AvisoInstalacion {
    texto: String,
    avance: f64,
}

/// Primera vez: baja yt-dlp y ffmpeg. También actualiza yt-dlp cada pocos días.
#[tauri::command]
async fn preparar(app: AppHandle, estado: State<'_, Estado>) -> Result<String, String> {
    let _guardia = estado.instalando.lock().await;
    let app2 = app.clone();
    let h = herramientas::instalar(&estado.bin, move |texto, avance| {
        let _ = app2.emit("instalacion", AvisoInstalacion { texto: texto.into(), avance });
    })
    .await?;

    let toca = {
        let a = estado.ajustes.lock().unwrap();
        ahora().saturating_sub(a.ultima_actualizacion) > ACTUALIZAR_CADA
    };
    if toca {
        let _ = app.emit("instalacion", AvisoInstalacion { texto: "Buscando actualizaciones".into(), avance: 1.0 });
        if h.actualizar_ytdlp().await.is_ok() {
            estado.ajustes.lock().unwrap().ultima_actualizacion = ahora();
            estado.guardar_ajustes();
        }
    }
    Ok(h.version_ytdlp().await.unwrap_or_default())
}

#[tauri::command]
async fn actualizar_motor(estado: State<'_, Estado>) -> Result<String, String> {
    let _guardia = estado.instalando.lock().await;
    let v = estado.herramientas().actualizar_ytdlp().await?;
    estado.ajustes.lock().unwrap().ultima_actualizacion = ahora();
    estado.guardar_ajustes();
    Ok(v)
}

#[tauri::command]
async fn sondear(app: AppHandle, estado: State<'_, Estado>, url: String) -> Result<Sondeo, String> {
    let h = estado.herramientas();
    if cfg!(any(windows, target_os = "macos")) && sondeo::es_youtube(&url) && !h.tiene_deno() {
        let _guardia = estado.instalando.lock().await;
        if !h.tiene_deno() {
            let app2 = app.clone();
            herramientas::instalar_deno(&estado.bin, move |texto, avance| {
                let _ = app2.emit("instalacion", AvisoInstalacion { texto: texto.into(), avance });
            })
            .await?;
            let _ = app.emit("instalacion", AvisoInstalacion { texto: String::new(), avance: 1.0 });
        }
    }
    Ok(sondeo::sondear(&h, &url).await)
}

/// Busca en SoundCloud. Cada resultado trae un puntaje de qué tanto se parece a la búsqueda.
#[tauri::command]
async fn buscar(estado: State<'_, Estado>, consulta: String, cuantos: Option<u32>) -> Result<Vec<busqueda::Encontrado>, String> {
    busqueda::buscar(&estado.herramientas(), &consulta, cuantos.unwrap_or(10)).await
}

/// Puntaje mínimo para que el modo lista elija solo.
#[tauri::command]
fn puntaje_seguro() -> f64 {
    busqueda::PUNTAJE_SEGURO
}

#[tauri::command]
async fn descargar(app: AppHandle, estado: State<'_, Estado>, trabajo: Trabajo) -> Result<Resultado, Fallo> {
    let token = CancellationToken::new();
    estado.cancelar.lock().unwrap().insert(trabajo.id.clone(), token.clone());

    let cupo = tokio::select! {
        c = estado.cupos.clone().acquire_owned() => c.ok(),
        _ = token.cancelled() => None,
    };
    let resultado = match cupo {
        None => Err(Fallo {
            id: trabajo.id.clone(),
            estado: sondeo::Estado::Error,
            mensaje: "Cancelada".into(),
        }),
        Some(_cupo) => {
            let app2 = app.clone();
            descarga::descargar(&estado.herramientas(), &trabajo, &estado.temporal, token, move |p: Progreso| {
                let _ = app2.emit("progreso", p);
            })
            .await
        }
    };
    estado.cancelar.lock().unwrap().remove(&trabajo.id);

    if let Ok(r) = &resultado {
        let entrada = Entrada {
            id: format!("{}-{}", ahora(), trabajo.id),
            titulo: trabajo.meta.titulo.clone(),
            artista: trabajo.meta.artista.clone(),
            ruta: r.ruta.to_string_lossy().into(),
            formato: r
                .ruta
                .extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or_default(),
            url: trabajo.url.clone(),
            portada: trabajo.portada.clone(),
            fecha: ahora(),
        };
        if let Ok(lista) = historial::agregar(&estado.archivo_historial(), entrada) {
            let _ = app.emit("historial", lista);
        }
    }
    resultado
}

#[tauri::command]
fn cancelar(estado: State<'_, Estado>, id: String) {
    if let Some(t) = estado.cancelar.lock().unwrap().get(&id) {
        t.cancel();
    }
}

#[tauri::command]
fn guardar_ajustes(estado: State<'_, Estado>, carpeta: PathBuf, salida: Salida) {
    {
        let mut a = estado.ajustes.lock().unwrap();
        a.carpeta = carpeta;
        a.salida = salida;
    }
    estado.guardar_ajustes();
}

#[tauri::command]
fn quitar_del_historial(estado: State<'_, Estado>, id: String) -> Result<Vec<Entrada>, String> {
    historial::quitar(&estado.archivo_historial(), &id)
}

#[tauri::command]
fn vaciar_historial(estado: State<'_, Estado>) -> Result<Vec<Entrada>, String> {
    historial::guardar(&estado.archivo_historial(), &[])?;
    Ok(vec![])
}

#[tauri::command]
fn existe(ruta: String) -> bool {
    Path::new(&ruta).exists()
}

#[tauri::command]
fn abrir(ruta: String) -> Result<(), String> {
    if !Path::new(&ruta).exists() {
        return Err("El archivo ya no está ahí.".into());
    }
    tauri_plugin_opener::open_path(ruta, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn mostrar_en_carpeta(ruta: String) -> Result<(), String> {
    let p = PathBuf::from(&ruta);
    if p.is_dir() {
        return tauri_plugin_opener::open_path(ruta, None::<&str>).map_err(|e| e.to_string());
    }
    if !p.exists() {
        return Err("El archivo ya no está ahí.".into());
    }
    tauri_plugin_opener::reveal_item_in_dir(p).map_err(|e| e.to_string())
}

#[tauri::command]
fn abrir_carpeta(ruta: String) -> Result<(), String> {
    std::fs::create_dir_all(&ruta).map_err(|e| e.to_string())?;
    tauri_plugin_opener::open_path(ruta, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn abrir_link(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Link no válido".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let rutas = app.path();
            let datos = rutas.app_data_dir()?;
            let local = rutas.app_local_data_dir()?;
            let bin = local.join("bin");
            let temporal = local.join("temporal");
            std::fs::create_dir_all(&datos)?;
            std::fs::create_dir_all(&bin)?;
            let _ = std::fs::remove_dir_all(&temporal); // restos de descargas interrumpidas
            std::fs::create_dir_all(&temporal)?;

            let carpeta_defecto = rutas
                .audio_dir()
                .or_else(|_| rutas.download_dir())
                .or_else(|_| rutas.home_dir())?
                .join("WAVDWNLD");
            let ajustes = std::fs::read(datos.join("ajustes.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Ajustes>(&b).ok())
                .unwrap_or(Ajustes { carpeta: carpeta_defecto, salida: Salida::default(), ultima_actualizacion: 0 });

            app.manage(Estado {
                datos,
                bin,
                temporal,
                ajustes: Mutex::new(ajustes),
                cupos: Arc::new(Semaphore::new(SIMULTANEAS)),
                cancelar: Mutex::new(HashMap::new()),
                instalando: tokio::sync::Mutex::new(()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            inicio,
            preparar,
            actualizar_motor,
            sondear,
            buscar,
            puntaje_seguro,
            descargar,
            cancelar,
            guardar_ajustes,
            quitar_del_historial,
            vaciar_historial,
            existe,
            abrir,
            mostrar_en_carpeta,
            abrir_carpeta,
            abrir_link,
        ])
        .run(tauri::generate_context!())
        .expect("no se pudo iniciar WAVDWNLD");
}
