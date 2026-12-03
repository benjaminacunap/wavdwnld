//! Motor de WAVDWNLD: todo lo que no es interfaz.

pub mod busqueda;
pub mod descarga;
pub mod etiquetas;
pub mod herramientas;
pub mod historial;
pub mod meta;
pub mod salida;
pub mod sondeo;

pub use tokio_util::sync::CancellationToken;
