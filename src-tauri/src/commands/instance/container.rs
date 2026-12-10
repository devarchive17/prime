use crate::services::InstanceManager;
use crate::services::container::{
    AvailableContent, ContainerContentEntry, ContainerManager, ContainerManifest, ContainerSummary,
    ContentKind,
};
use std::path::PathBuf;

use super::launch::validate_uuid;

#[tauri::command]
pub async fn list_containers() -> Result<Vec<ContainerSummary>, String> {
    Ok(ContainerManager::registry().await)
}

#[tauri::command]
pub async fn get_container_manifest(id: String) -> Result<ContainerManifest, String> {
    validate_uuid(&id)?;
    ContainerManager::get_manifest(&id).await
}

#[tauri::command]
pub async fn set_container_manifest(id: String, manifest: ContainerManifest) -> Result<(), String> {
    validate_uuid(&id)?;
    ContainerManager::set_manifest(&id, manifest).await
}

#[tauri::command]
pub async fn sync_container_content(instance_id: String) -> Result<Vec<String>, String> {
    validate_uuid(&instance_id)?;
    let handle = InstanceManager::get()
        .get_handle(&instance_id)
        .await
        .ok_or_else(|| "Papi instancia no encontrada".to_string())?;
    let game_dir = handle.get_game_dir().await;
    ContainerManager::deploy(&handle, game_dir).await
}

#[tauri::command]
pub async fn list_available_content() -> Result<Vec<AvailableContent>, String> {
    Ok(ContainerManager::list_available().await)
}

#[tauri::command]
pub async fn add_container_content(
    instance_id: String,
    source_path: PathBuf,
    kind: ContentKind,
    file_name: String,
) -> Result<ContainerContentEntry, String> {
    validate_uuid(&instance_id)?;
    ContainerManager::add_content(&instance_id, source_path, kind, file_name).await
}

#[tauri::command]
pub async fn adopt_local_content(
    instance_id: String,
    kind: ContentKind,
    file_name: String,
) -> Result<ContainerContentEntry, String> {
    validate_uuid(&instance_id)?;
    ContainerManager::adopt_local(&instance_id, kind, file_name).await
}

#[tauri::command]
pub async fn remove_container_content(
    instance_id: String,
    content_id: String,
    file_name: String,
) -> Result<(), String> {
    validate_uuid(&instance_id)?;
    ContainerManager::remove_content(&instance_id, &content_id, &file_name).await
}
