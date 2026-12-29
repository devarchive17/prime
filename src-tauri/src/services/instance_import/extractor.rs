//! Extracción y normalización de archivos ZIP de instancias externas.

use super::types::ImportError;
use crate::core::PathManager;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;
use tracing::{info, warn};
use zellkern::path_security::ConfinedDir;
use zip::read::ZipArchive;

const STAGING_PREFIX: &str = "cubic_instance_import_";
/// Una extracción más vieja que esto quedó abandonada (cierre o caída).
pub(super) const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Subcarpeta de la caché reservada a las extracciones temporales. Está en el
/// disco del launcher para poder mover los archivos en vez de copiarlos, y es
/// el único sitio donde se mueve o se limpia algo.
pub(super) fn staging_root() -> PathBuf {
    PathManager::get().cache_subdir("instance-import")
}

/// Extrae un ZIP a un directorio temporal dentro de `staging_root`, normalizando
/// la raíz si el ZIP contiene una única carpeta de primer nivel. Devuelve el
/// temporal (que se borra al soltarlo) y la raíz de la instancia.
pub(super) fn extract_instance_archive(
    archive_path: &Path,
    staging_root: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(TempDir, PathBuf), ImportError> {
    let file = File::open(archive_path)
        .map_err(|e| ImportError::InvalidArchive(format!("No se pudo abrir el archivo: {e}")))?;

    let mut archive = ZipArchive::new(file)
        .map_err(|e| ImportError::InvalidArchive(format!("No es un archivo ZIP válido: {e}")))?;

    std::fs::create_dir_all(staging_root)?;
    let temporary = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempdir_in(staging_root)?;
    zellkern::path_security::extract_zip_staging(&mut archive, temporary.path(), progress)
        .map_err(|e| ImportError::ExtractionFailed(e.to_string()))?;
    let preview_dir = normalize_root(temporary.path())?;
    info!("ZIP extraído a {:?}", temporary.path());
    Ok((temporary, preview_dir))
}

/// Borra extracciones abandonadas. Solo toca carpetas propias que estén
/// directamente dentro de `staging_root` y nunca sigue enlaces.
pub(super) fn remove_stale(staging_root: &Path, max_age: Duration) {
    let Ok(root) = ConfinedDir::open_existing(staging_root) else {
        return;
    };
    let Ok(names) = root.entries() else {
        return;
    };
    for name in names {
        if !name.to_string_lossy().starts_with(STAGING_PREFIX) {
            continue;
        }
        let stale = std::fs::symlink_metadata(staging_root.join(&name))
            .ok()
            .filter(|meta| meta.is_dir())
            .and_then(|meta| meta.modified().ok())
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= max_age);
        if stale && let Err(e) = root.remove_dir_all(Path::new(&name)) {
            warn!("No se pudo borrar la extracción abandonada {name:?}: {e}");
        }
    }
}

/// Si el directorio extraído contiene exactamente una subcarpeta (y nada más),
/// asume que esa subcarpeta es la raíz real de la instancia.
fn normalize_root(temp_dir: &Path) -> Result<PathBuf, ImportError> {
    let entries: Vec<_> = std::fs::read_dir(temp_dir)
        .map_err(|e| ImportError::ExtractionFailed(e.to_string()))?
        .filter_map(|e| e.ok())
        .collect();

    let folders: Vec<_> = entries.iter().filter(|e| e.path().is_dir()).collect();

    if folders.len() == 1 && entries.len() == 1 {
        return Ok(folders[0].path());
    }

    Ok(temp_dir.to_path_buf())
}
