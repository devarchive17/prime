use crate::services::{ContainerCard, InstanceManager};

#[tauri::command]
pub async fn list_container_cards() -> Result<Vec<ContainerCard>, String> {
    Ok(InstanceManager::get().get_container_cards().await)
}
