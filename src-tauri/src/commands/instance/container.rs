use crate::services::InstanceManager;
use crate::services::container::{
    AvailableContent, ContainerContentEntry, ContainerDependent, ContainerManager,
    ContainerManifest, ContainerSummary, ContentKind, ContentStorage, InstalledContentItem,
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
pub async fn convert_container_storage(
    id: String,
    target: ContentStorage,
) -> Result<usize, String> {
    validate_uuid(&id)?;
    ContainerManager::convert_storage(&id, target).await
}

#[tauri::command]
pub async fn sync_container_content(instance_id: String) -> Result<Vec<String>, String> {
    validate_uuid(&instance_id)?;
    let handle = InstanceManager::get()
        .get_handle(&instance_id)
        .await
        .ok_or_else(|| "Contenedor no encontrado".to_string())?;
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
    source_container_id: Option<String>,
) -> Result<ContainerContentEntry, String> {
    validate_uuid(&instance_id)?;
    if let Some(source_id) = source_container_id.as_deref() {
        validate_uuid(source_id)?;
    }
    ContainerManager::add_content(
        &instance_id,
        source_path,
        kind,
        file_name,
        source_container_id,
    )
    .await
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

#[tauri::command]
pub async fn list_container_dependents(id: String) -> Result<Vec<ContainerDependent>, String> {
    validate_uuid(&id)?;
    Ok(ContainerManager::dependents(&id).await)
}

#[tauri::command]
pub async fn list_container_content(
    kind: ContentKind,
) -> Result<Vec<InstalledContentItem>, String> {
    Ok(ContainerManager::installed_content(kind).await)
}

#[tauri::command]
pub async fn redownload_container_content(
    instance_id: String,
    content_id: Option<String>,
    kind: ContentKind,
    file_name: String,
) -> Result<(), String> {
    validate_uuid(&instance_id)?;
    ContainerManager::redownload_content(&instance_id, content_id.as_deref(), kind, &file_name)
        .await
}
