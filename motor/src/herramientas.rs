//! yt-dlp, ffmpeg y deno: dónde están, cómo se instalan y cómo se ejecutan.

use futures_util::StreamExt;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

// Lo que se descarga depende del sistema.
#[cfg(not(target_os = "macos"))]
mod urls {
    pub const YTDLP: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
    /// (url del zip, archivos que trae)
    pub const FFMPEG: &[(&str, &[&str])] = &[(
        "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
        &["ffmpeg.exe", "ffprobe.exe"],
    )];
    pub const DENO: (&str, &[&str]) = (
        "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip",
        &["deno.exe"],
    );
}

#[cfg(target_os = "macos")]
mod urls {
    pub const YTDLP: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos";
    #[cfg(target_arch = "aarch64")]
    pub const FFMPEG: &[(&str, &[&str])] = &[
        ("https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffmpeg.zip", &["ffmpeg"]),
        ("https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffprobe.zip", &["ffprobe"]),
    ];
    #[cfg(not(target_arch = "aarch64"))]
    pub const FFMPEG: &[(&str, &[&str])] = &[
        ("https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffmpeg.zip", &["ffmpeg"]),
        ("https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffprobe.zip", &["ffprobe"]),
    ];
    #[cfg(target_arch = "aarch64")]
    pub const DENO: (&str, &[&str]) = (
        "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-apple-darwin.zip",
        &["deno"],
    );
    #[cfg(not(target_arch = "aarch64"))]
    pub const DENO: (&str, &[&str]) = (
        "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-apple-darwin.zip",
        &["deno"],
    );
}

/// En Mac y Linux los programas descargados necesitan permiso de ejecución.
fn hacer_ejecutable(_ruta: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_ruta, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Herramientas {
    pub ytdlp: PathBuf,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    /// Carpeta que se antepone al PATH (allí vive deno en Windows).
    pub carpeta: Option<PathBuf>,
}

impl Herramientas {
    /// Herramientas instaladas por la app dentro de `carpeta` (Windows).
    pub fn en(carpeta: &Path) -> Self {
        let exe = if cfg!(windows) { ".exe" } else { "" };
        Self {
            ytdlp: carpeta.join(format!("yt-dlp{exe}")),
            ffmpeg: carpeta.join(format!("ffmpeg{exe}")),
            ffprobe: carpeta.join(format!("ffprobe{exe}")),
            carpeta: Some(carpeta.to_path_buf()),
        }
    }

    /// Para pruebas: rutas explícitas.
    pub fn con_rutas(ytdlp: PathBuf, ffmpeg: PathBuf, ffprobe: PathBuf) -> Self {
        Self { ytdlp, ffmpeg, ffprobe, carpeta: None }
    }

    pub fn faltantes(&self) -> Vec<&'static str> {
        let mut f = vec![];
        if !self.ytdlp.exists() {
            f.push("yt-dlp");
        }
        if !self.ffmpeg.exists() || !self.ffprobe.exists() {
            f.push("ffmpeg");
        }
        f
    }

    pub fn tiene_deno(&self) -> bool {
        self.carpeta
            .as_ref()
            .map(|c| c.join(if cfg!(windows) { "deno.exe" } else { "deno" }).exists())
            .unwrap_or(false)
    }

    /// Comando sin ventana de consola, que muere si se suelta.
    pub fn comando(&self, programa: impl AsRef<OsStr>) -> Command {
        let mut c = Command::new(programa);
        c.kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if let Some(dir) = &self.carpeta {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let mut rutas = vec![dir.clone()];
            rutas.extend(std::env::split_paths(&path));
            if let Ok(p) = std::env::join_paths(rutas) {
                c.env("PATH", p);
            }
        }
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            c.creation_flags(CREATE_NO_WINDOW);
        }
        c
    }

    pub fn ytdlp(&self) -> Command {
        let mut c = self.comando(&self.ytdlp);
        if let Some(dir) = self.ffmpeg.parent() {
            c.arg("--ffmpeg-location").arg(dir);
        }
        c.arg("--no-config").arg("--encoding").arg("utf-8");
        c.env("PYTHONIOENCODING", "utf-8");
        c
    }

    pub async fn version_ytdlp(&self) -> Option<String> {
        let out = self.comando(&self.ytdlp).arg("--version").output().await.ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// `yt-dlp -U`: los sitios cambian seguido y esto arregla la mayoría de los errores.
    pub async fn actualizar_ytdlp(&self) -> Result<String, String> {
        let out = self
            .comando(&self.ytdlp)
            .arg("-U")
            .output()
            .await
            .map_err(|e| format!("No pude ejecutar yt-dlp: {e}"))?;
        let texto = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if out.status.success() {
            Ok(self.version_ytdlp().await.unwrap_or_default())
        } else {
            Err(texto.trim().lines().last().unwrap_or("Error al actualizar").to_string())
        }
    }
}

/// Descarga un archivo mostrando progreso (0..1).
async fn bajar(url: &str, destino: &Path, progreso: &(dyn Fn(f64) + Send + Sync)) -> Result<(), String> {
    let cliente = reqwest::Client::builder()
        .user_agent("WAVDWNLD")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = cliente
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("No pude descargar {url}: {e}"))?;
    let total = resp.content_length().unwrap_or(0);
    let tmp = destino.with_extension("descargando");
    let mut f = tokio::fs::File::create(&tmp).await.map_err(|e| e.to_string())?;
    let mut hecho: u64 = 0;
    let mut flujo = resp.bytes_stream();
    while let Some(trozo) = flujo.next().await {
        let trozo = trozo.map_err(|e| format!("Se cortó la descarga: {e}"))?;
        f.write_all(&trozo).await.map_err(|e| e.to_string())?;
        hecho += trozo.len() as u64;
        if total > 0 {
            progreso(hecho as f64 / total as f64);
        }
    }
    f.flush().await.map_err(|e| e.to_string())?;
    drop(f);
    tokio::fs::rename(&tmp, destino).await.map_err(|e| e.to_string())?;
    Ok(())
}

/// Extrae de un zip los archivos cuyo nombre final coincide.
fn extraer(zip_path: &Path, nombres: &[&str], carpeta: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("Zip dañado: {e}"))?;
    let mut encontrados = 0;
    for i in 0..z.len() {
        let mut ent = z.by_index(i).map_err(|e| e.to_string())?;
        let nombre = ent.name().map_err(|e| e.to_string())?.rsplit('/').next().unwrap_or("").to_string();
        if nombres.contains(&nombre.as_str()) {
            let mut datos = Vec::new();
            ent.read_to_end(&mut datos).map_err(|e| e.to_string())?;
            let destino = carpeta.join(&nombre);
            let tmp = destino.with_extension("nuevo");
            std::fs::write(&tmp, datos).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &destino).map_err(|e| e.to_string())?;
            hacer_ejecutable(&destino)?;
            encontrados += 1;
        }
    }
    if encontrados < nombres.len() {
        return Err(format!("El zip no traía {}", nombres.join(", ")));
    }
    Ok(())
}

/// Instala lo que falte. `progreso(texto, 0..1)`.
pub async fn instalar(
    carpeta: &Path,
    progreso: impl Fn(&str, f64) + Send + Sync,
) -> Result<Herramientas, String> {
    tokio::fs::create_dir_all(carpeta).await.map_err(|e| e.to_string())?;
    let h = Herramientas::en(carpeta);
    if !h.ytdlp.exists() {
        progreso("Descargando yt-dlp", 0.0);
        bajar(urls::YTDLP, &h.ytdlp, &|p| progreso("Descargando yt-dlp", p)).await?;
        hacer_ejecutable(&h.ytdlp)?;
    }
    if !h.ffmpeg.exists() || !h.ffprobe.exists() {
        for (i, (url, nombres)) in urls::FFMPEG.iter().enumerate() {
            let zip = carpeta.join(format!("ffmpeg-{i}.zip"));
            progreso("Descargando ffmpeg", 0.0);
            bajar(url, &zip, &|p| progreso("Descargando ffmpeg", p)).await?;
            progreso("Descomprimiendo ffmpeg", 1.0);
            let (z, c) = (zip.clone(), carpeta.to_path_buf());
            tokio::task::spawn_blocking(move || extraer(&z, nombres, &c))
                .await
                .map_err(|e| e.to_string())??;
            let _ = tokio::fs::remove_file(&zip).await;
        }
    }
    Ok(h)
}

/// Deno lo necesita yt-dlp para YouTube; se baja solo cuando hace falta.
pub async fn instalar_deno(carpeta: &Path, progreso: impl Fn(&str, f64) + Send + Sync) -> Result<(), String> {
    let zip = carpeta.join("deno.zip");
    let (url, nombres) = urls::DENO;
    progreso("Descargando componente para YouTube", 0.0);
    bajar(url, &zip, &|p| progreso("Descargando componente para YouTube", p)).await?;
    let (z, c) = (zip.clone(), carpeta.to_path_buf());
    tokio::task::spawn_blocking(move || extraer(&z, nombres, &c))
        .await
        .map_err(|e| e.to_string())??;
    let _ = tokio::fs::remove_file(&zip).await;
    Ok(())
}
