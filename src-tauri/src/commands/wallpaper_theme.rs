use crate::services::wallpaper_theme::create_theme_from_wallpaper;
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::command;
use tracing::warn;

/// Deriva los colores del tema desde el fondo. Ante cualquier fallo devuelve
/// el tema base sin cambios: la UI nunca se queda sin colores.
#[command]
pub async fn create_wallpaper_theme(
    wallpaper_path: String,
    base_variables: HashMap<String, String>,
) -> Result<HashMap<String, String>, String> {
    let path = PathBuf::from(&wallpaper_path);
    let base = base_variables.clone();
    let derived =
        tokio::task::spawn_blocking(move || create_theme_from_wallpaper(&path, &base)).await;

    match derived {
        Ok(Ok(variables)) => Ok(variables),
        Ok(Err(error)) => {
            warn!("No se pudo derivar el tema del fondo: {error}");
            Ok(base_variables)
        }
        Err(error) => {
            warn!("No se pudo derivar el tema del fondo: {error}");
            Ok(base_variables)
        }
    }
}
