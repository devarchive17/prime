use crate::core::{PathManager, atomic_file};
use crate::services::image_pipeline;
use std::path::PathBuf;
use tauri::command;
use tracing::info;

#[command]
pub async fn set_custom_wallpaper(source_path: String) -> Result<String, String> {
    let src = PathBuf::from(&source_path);
    let metadata = tokio::fs::metadata(&src)
        .await
        .map_err(|e| format!("No se pudo leer el archivo: {e}"))?;
    if !metadata.is_file() {
        return Err("La ruta seleccionada no es un archivo".into());
    }

    // Decodificar y recomprimir fuera del runtime async: es CPU-bound.
    let normalized =
        tokio::task::spawn_blocking(move || image_pipeline::normalize_wallpaper_file(&src))
            .await
            .map_err(|e| format!("No se pudo procesar la imagen: {e}"))??;

    let dir = PathManager::get().get_wallpapers_dir().to_path_buf();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("No se pudo crear el directorio de fondos: {e}"))?;
    let dest = dir.join(&normalized.file_name);
    let bytes = normalized.bytes;
    let write_dest = dest.clone();
    tokio::task::spawn_blocking(move || atomic_file::write(&write_dest, &bytes))
        .await
        .map_err(|e| format!("No se pudo guardar el fondo: {e}"))?
        .map_err(|e| format!("No se pudo guardar el fondo: {e}"))?;

    info!("Fondo personalizado guardado en {:?}", dest);
    Ok(dest.to_string_lossy().into_owned())
}

/// Borra un fondo que dejó de usarse. Solo toca archivos generados por
/// `set_custom_wallpaper` dentro del directorio de fondos.
#[command]
pub async fn remove_custom_wallpaper_file(path: String) -> Result<(), String> {
    let dir = PathManager::get().get_wallpapers_dir();
    let candidate = PathBuf::from(path);
    if candidate.parent() != Some(dir) {
        return Ok(());
    }
    let name = candidate
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if !(name.starts_with("wallpaper_") && name.ends_with(".jpg")) {
        return Ok(());
    }

    match tokio::fs::remove_file(&candidate).await {
        Ok(()) => info!("Fondo anterior eliminado: {:?}", candidate),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!("No se pudo eliminar el fondo anterior: {error}"));
        }
    }
    Ok(())
}
