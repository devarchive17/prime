//! Sistema genérico de importación de instancias desde archivos ZIP de otros launchers.
//!
//! La arquitectura se basa en un trait `InstanceImporter` y un registro de providers.
//! Para agregar soporte a un nuevo launcher, solo hay que implementar `InstanceImporter`
//! y registrarlo en `IMPORTERS`.

mod extractor;
mod launchers;
pub mod migration;
mod preview;
pub mod types;

pub use preview::{cancel_preview, clear_previews};
pub use types::{ImportError, InstanceImportPlan, sanitize_instance_name};

use crate::core::{AppEvent, emit};
use crate::services::{DownloadQueue, InstanceDto, InstanceHandle, InstanceManager};
use serde::Serialize;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use tracing::{info, warn};

/// Bytes descomprimidos durante el análisis de un ZIP.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ImportProgress {
    pub current: u64,
    pub total: u64,
}

/// Trait que debe implementar cada launcher soportado.
pub trait InstanceImporter: Send + Sync {
    /// Identificador interno (snake_case).
    fn id(&self) -> &'static str;

    /// Nombre legible para la UI.
    fn display_name(&self) -> &'static str;

    /// Devuelve `true` si el directorio preview parece ser una instancia de este launcher.
    fn detect(&self, preview_dir: &Path) -> bool;

    /// Produce un plan de importación sin mutar nada externo.
    fn preview(&self, preview_dir: &Path) -> Result<InstanceImportPlan, ImportError>;

    /// Ejecuta la importación real.
    fn import<'a>(
        &'a self,
        preview_dir: &'a Path,
        target_name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<InstanceDto, ImportError>> + Send + 'a>>;
}

/// Registro global de providers, ordenado por prioridad.
static IMPORTERS: &[&dyn InstanceImporter] = &[
    &launchers::CubicProvider,
    &launchers::MultimcProvider,
    &launchers::LegacyProvider,
];

/// Detecta el formato de un archivo ZIP y devuelve un plan de importación.
pub async fn detect_instance_zip(
    archive_path: &Path,
    progress: impl FnMut(ImportProgress) + Send + 'static,
) -> Result<InstanceImportPlan, ImportError> {
    detect_in(extractor::staging_root(), archive_path, progress).await
}

async fn detect_in(
    staging_root: PathBuf,
    archive_path: &Path,
    mut progress: impl FnMut(ImportProgress) + Send + 'static,
) -> Result<InstanceImportPlan, ImportError> {
    let archive = archive_path.to_path_buf();
    let (staging, preview_dir) = tokio::task::spawn_blocking(move || {
        extractor::remove_stale(&staging_root, extractor::STALE_AFTER);
        extractor::extract_instance_archive(&archive, &staging_root, &mut |current, total| {
            progress(ImportProgress { current, total })
        })
    })
    .await
    .map_err(|e| ImportError::ExtractionFailed(e.to_string()))??;

    // Cualquier salida sin registrar la sesión borra `staging` al soltarlo.
    for importer in IMPORTERS {
        if importer.detect(&preview_dir) {
            info!(
                "Formato detectado '{}' para {:?}",
                importer.display_name(),
                archive_path
            );
            let mut plan = importer.preview(&preview_dir)?;
            plan.preview_token = preview::register_preview(staging.keep(), preview_dir);
            return Ok(plan);
        }
    }

    warn!(
        "Ningún provider reconoció el archivo ZIP {:?}",
        archive_path
    );
    Err(ImportError::FormatUnknown)
}

/// Importa una instancia desde una sesión de preview previamente creada por
/// `detect_instance_zip`.
pub async fn import_instance_zip(
    preview_token: &str,
    target_name: &str,
) -> Result<InstanceDto, ImportError> {
    consume_preview(preview_token, |preview_dir| async move {
        for importer in IMPORTERS {
            if importer.detect(&preview_dir) {
                return importer.import(&preview_dir, target_name).await;
            }
        }
        Err(ImportError::FormatUnknown)
    })
    .await
}

/// Ejecuta `run` sobre la extracción de la sesión y la borra, acabe como acabe.
async fn consume_preview<T, F: Future<Output = Result<T, ImportError>>>(
    preview_token: &str,
    run: impl FnOnce(PathBuf) -> F,
) -> Result<T, ImportError> {
    let session = preview::take_preview(preview_token).ok_or(ImportError::UnknownPreviewSession)?;
    let result = run(session.preview_dir().to_path_buf()).await;
    session.cleanup().await;
    result
}

/// Borra el contenedor que acaba de crear una importación si no llegó a
/// completarse. `handle` solo puede ser el que devolvió `create_instance`.
async fn discard_on_error(
    manager: &InstanceManager,
    handle: &InstanceHandle,
    result: Result<(), ImportError>,
) -> Result<(), ImportError> {
    if result.is_err()
        && let Err(e) = manager.delete_instance(&handle.uuid).await
    {
        warn!("No se pudo descartar la importación incompleta: {e}");
    }
    result
}

/// Encola la versión y avisa a la interfaz del contenedor ya completo.
async fn finish_import(handle: &InstanceHandle, version_id: String) -> InstanceDto {
    DownloadQueue::get().enqueue(version_id).await;
    emit(AppEvent::InstanceCreated {
        id: handle.uuid.to_string().into(),
        dto: handle.to_dto().await,
    });
    handle.to_dto().await
}

#[cfg(test)]
#[path = "../../tests/services/instance_import/import.rs"]
mod tests;
