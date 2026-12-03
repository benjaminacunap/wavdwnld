# WAVDWNLD

Descarga canciones de SoundCloud, YouTube y otros sitios en WAV, AIFF, FLAC o MP3, con título, artista y portada incluidos.

- **Busca temas de SoundCloud** directo desde la app, o pega links, sets y playlists.
- **Pega una lista de canciones** (una por línea, o importa un .txt) y la app busca cada una y elige la versión correcta.
- **Escucha antes de bajar** con el reproductor oficial de SoundCloud, para confirmar que es el tema que buscas.
- Antes de bajar ves la portada, el artista y la duración, y puedes corregir las etiquetas.
- Eliges formato y calidad: WAV/AIFF/FLAC de 16 o 24 bits a 44,1 o 48 kHz, MP3 de 320 kbps o V0, u Original sin convertir.
- **Si una canción tiene DRM (protección anticopia), la app te avisa y no la descarga.**
- Guarda un historial con botones para abrir cada archivo o ir a su carpeta.

## Instalar en Windows (10 y 11)

1. Entra a **[Releases](../../releases/latest)** y descarga el archivo que termina en `-setup.exe`.
2. Ábrelo. Se instala solo para tu usuario y no pide permisos de administrador.
3. La primera vez que abres WAVDWNLD, descarga sus herramientas (yt-dlp y FFmpeg, unos 150 MB). Esto pasa una sola vez.

WAVDWNLD no tiene firma digital (un certificado cuesta dinero), así que Windows puede desconfiar:

- **"Windows protegió su PC" (SmartScreen):** haz clic en *Más información* y luego en *Ejecutar de todas formas*. Es solo la primera vez.
- **"Smart App Control bloqueó…":** Smart App Control no permite excepciones para una app sin firma. Hay que apagarlo en *Seguridad de Windows → Control de aplicaciones y navegador → Configuración de Smart App Control → Desactivado*. Mientras esté activado, WAVDWNLD no puede funcionar, porque las herramientas que usa por dentro (yt-dlp y FFmpeg) tampoco tienen firma. Muchos PC no lo tienen activado: solo viene en instalaciones nuevas de Windows 11.

## Instalar en Mac (macOS 11 o superior, Apple Silicon e Intel)

1. Entra a **[Releases](../../releases/latest)** y descarga el archivo `.dmg`.
2. Ábrelo y arrastra **WAVDWNLD** a la carpeta **Aplicaciones**.
3. Abre WAVDWNLD. La primera vez macOS dirá que no puede verificar la app: haz clic en **Listo** (no en "Mover a la papelera").
4. Ve a  → **Configuración del Sistema → Privacidad y seguridad**, baja hasta **Seguridad** y haz clic en **Abrir igualmente** junto a WAVDWNLD. Ingresa tu contraseña. El botón aparece durante una hora después del intento.
5. Desde ahí se abre normal, con doble clic.

Si en vez de eso macOS dice que la app **"está dañada"**, abre la app **Terminal**, pega esta línea y presiona Enter:

```
xattr -dr com.apple.quarantine /Applications/WAVDWNLD.app
```

La app no está dañada: es el mensaje que muestra macOS para apps descargadas que no pasaron por la revisión pagada de Apple.

## Usar

En el cuadro de arriba puedes escribir tres cosas:

- **El nombre de un tema** (por ejemplo `Mochakk Da Fonk`): aparecen los resultados de SoundCloud. Escúchalos con 🎧 y agrega el que quieras.
- **Uno o varios links** de canciones, sets o playlists.
- **Una lista de canciones**, una por línea (`Artista - Tema`). Sirven tracklists copiados tal cual, con numeración u horas (`03. Artista - Tema`, `[01:12] Artista - Tema`). La app busca cada una y elige la coincidencia más clara; si no está segura, la marca como **Elige cuál es** para que escojas tú con el botón de flechas. También puedes usar **Importar lista** con un archivo .txt.

Después elige el formato y la calidad, revisa las etiquetas con el lápiz si quieres, y presiona **Descargar**.

Atajo: `Ctrl + V` (o `⌘ + V` en Mac) en cualquier parte de la ventana pega y procesa lo que tengas copiado.

Los archivos quedan como `Artista - Título.wav` en la carpeta que elijas (por defecto, `Música\WAVDWNLD`).

**Sobre la calidad:** SoundCloud y YouTube entregan audio comprimido. Pasarlo a WAV, FLAC o 24 bits no recupera calidad perdida; sirve porque muchos programas de DJ y edición trabajan mejor con esos formatos. *Original* guarda el audio exactamente como lo entrega el sitio.

**Portadas en WAV:** quedan guardadas dentro del archivo y las muestran rekordbox, Serato, Traktor, Mp3tag, etc. El Explorador de Windows no muestra portadas de archivos WAV.

**Si un link deja de funcionar:** ve a *Ajustes → Actualizar ahora*. Los sitios cambian seguido y casi siempre se arregla así. La app también se actualiza sola cada tres días.

## Uso responsable

Descarga solo música tuya, con descarga autorizada por el artista o con una licencia que lo permita. Que algo se pueda descargar no significa que tengas derecho a usarlo.

## Para quien quiera modificarla

- `motor/`: la lógica en Rust (yt-dlp, conversión con FFmpeg, etiquetas y portada con `lofty`). `cargo test -p motor` corre las pruebas.
- `src-tauri/`: la app de escritorio (Tauri 2).
- `ui/`: la interfaz (HTML, CSS y JavaScript sin frameworks). Puedes abrir `ui/index.html` en un navegador para verla con datos de ejemplo.
- Cada cambio subido a `main` compila los instaladores de Windows y Mac automáticamente (`.github/workflows/compilar.yml`) y lo publica en *Releases*. Para publicar una versión nueva, sube el número de `version` en `src-tauri/tauri.conf.json`.

Código bajo licencia MIT. Usa [yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense), [FFmpeg](https://ffmpeg.org) (GPL, se descarga aparte; en Mac, las compilaciones de [Martin Riedl](https://ffmpeg.martin-riedl.de)) y la tipografía Bricolage Grotesque (SIL Open Font License).
