use crate::services::{ImportProgress, InstanceDto, InstanceImportPlan};
use std::path::Path;
use tauri::ipc::Channel;

#[tauri::command]
pub async fn detect_instance_zip(
    path: String,
    on_progress: Channel<ImportProgress>,
) -> Result<InstanceImportPlan, String> {
    tracing::info!("Detectando instancia en archivo ZIP: {}", path);
    let mut last_percent = 0;
    let progress = move |progress: ImportProgress| {
        let percent = progress.current.saturating_mul(100) / progress.total.max(1);
        if percent != last_percent {
            last_percent = percent;
            let _ = on_progress.send(progress);
        }
    };
    crate::services::detect_instance_zip(Path::new(&path), progress)
        .await
        .map_err(|e| {
            tracing::error!("Error detectando instancia en ZIP: {}", e);
            e.to_string()
        })
}

#[tauri::command]
pub async fn import_instance_zip(
    preview_token: String,
    name: String,
) -> Result<InstanceDto, String> {
    tracing::info!(
        "Importando instancia desde preview '{}' como '{}'",
        preview_token,
        name
    );
    crate::services::import_instance_zip(&preview_token, &name)
        .await
        .map_err(|e| {
            tracing::error!("Error importando instancia desde ZIP: {}", e);
            e.to_string()
        })
}

#[tauri::command]
pub async fn cancel_instance_import(preview_token: String) -> Result<(), String> {
    tracing::info!("Cancelando sesión de preview: {}", preview_token);
    crate::services::cancel_preview(&preview_token).await;
    Ok(())
}
