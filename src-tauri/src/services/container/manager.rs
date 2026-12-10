use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::warn;

use crate::services::{InstanceHandle, InstanceManager};

use super::model::{ContainerContentEntry, ContainerManifest, ContentKind};
use super::store::{self, AvailableContent, InstanceScan, Linker};

/// Ajusta `resourcePacks` en el `options.txt` de `game_dir` según el manifiesto.
/// Lo comparte el deploy y el auto-apply de perfiles, que le sigue y pisaría la clave.
pub fn sync_options_txt(
    game_dir: &Path,
    entries: &[ContainerContentEntry],
) -> Result<crate::services::options_profiles::ResourcePacksOutcome, crate::core::AppError> {
    let enabled: Vec<String> = entries
        .iter()
        .filter(|e| e.enabled && e.kind == ContentKind::ResourcePack)
        .map(|e| e.file_name.clone())
        .collect();
    let disabled: Vec<String> = entries
        .iter()
        .filter(|e| !e.enabled && e.kind == ContentKind::ResourcePack)
        .map(|e| e.file_name.clone())
        .collect();
    crate::services::options_profiles::sync_resource_packs(game_dir, &enabled, &disabled)
}

/// Punto único de gestión del contenido de las Papi instancias.
pub struct ContainerManager;

impl ContainerManager {
    pub async fn get_manifest(id: &str) -> Result<ContainerManifest, String> {
        let handle = InstanceManager::get()
            .get_handle(id)
            .await
            .ok_or_else(|| "Papi instancia no encontrada".to_string())?;
        let mut manifest = handle.get_content_manifest().await;
        let root = store::content_root();
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        for entry in &mut manifest.entries {
            entry.broken = store::entry_broken(&root, &game_dir, &version, entry);
        }
        Ok(manifest)
    }

    pub async fn set_manifest(id: &str, mut manifest: ContainerManifest) -> Result<(), String> {
        manifest.validate()?;
        for entry in &mut manifest.entries {
            entry.broken = false;
        }
        let handle = InstanceManager::get()
            .get_handle(id)
            .await
            .ok_or_else(|| "Papi instancia no encontrada".to_string())?;

        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede editar el contenido mientras la Papi instancia está en ejecución"
                    .into(),
            );
        }
        handle.set_content_manifest(manifest).await;
        guard
            .save_if_dirty()
            .await
            .map_err(|e| format!("No se pudo guardar el manifiesto: {e}"))
    }

    pub async fn add_content(
        id: &str,
        source: PathBuf,
        kind: ContentKind,
        file_name: String,
    ) -> Result<ContainerContentEntry, String> {
        let handle = InstanceManager::get()
            .get_handle(id)
            .await
            .ok_or_else(|| "Papi instancia no encontrada".to_string())?;
        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede editar el contenido mientras la Papi instancia está en ejecución"
                    .into(),
            );
        }

        let mut manifest = handle.get_content_manifest().await;
        if manifest
            .entries
            .iter()
            .any(|e| e.kind == kind && e.file_name == file_name)
        {
            return Err(format!(
                "Ya hay contenido '{}' en el manifiesto de esta Papi instancia",
                file_name
            ));
        }
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let root = store::content_root();

        let added = {
            let (game_dir, version, root, source) =
                (game_dir.clone(), version.clone(), root.clone(), source);
            tokio::task::spawn_blocking(move || {
                store::add_entry(
                    &game_dir,
                    &version,
                    &root,
                    &source,
                    kind,
                    file_name,
                    Linker::default(),
                )
            })
            .await
            .map_err(|e| format!("La tarea de agregado falló: {e}"))??
        };

        manifest.entries.push(added.clone());
        handle.set_content_manifest(manifest).await;
        if let Err(e) = guard.save_if_dirty().await {
            let _ = tokio::task::spawn_blocking(move || {
                store::remove_entry(&game_dir, &version, &root, &added)
            })
            .await;
            return Err(format!("No se pudo guardar el manifiesto: {e}"));
        }
        Ok(added)
    }

    /// Adopta un archivo legacy ya suelto en el gameDir como entrada local,
    /// sin moverlo ni publicar blob.
    pub async fn adopt_local(
        id: &str,
        kind: ContentKind,
        file_name: String,
    ) -> Result<ContainerContentEntry, String> {
        let handle = InstanceManager::get()
            .get_handle(id)
            .await
            .ok_or_else(|| "Papi instancia no encontrada".to_string())?;
        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede editar el contenido mientras la Papi instancia está en ejecución"
                    .into(),
            );
        }
        let mut manifest = handle.get_content_manifest().await;
        if manifest
            .entries
            .iter()
            .any(|e| e.kind == kind && e.file_name == file_name)
        {
            return Err(format!(
                "Ya hay contenido '{}' en el manifiesto de esta Papi instancia",
                file_name
            ));
        }
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let added = tokio::task::spawn_blocking(move || {
            store::register_local(&game_dir, &version, kind, &file_name)
        })
        .await
        .map_err(|e| format!("La tarea de adopción falló: {e}"))??;
        manifest.entries.push(added.clone());
        handle.set_content_manifest(manifest).await;
        guard
            .save_if_dirty()
            .await
            .map_err(|e| format!("No se pudo guardar el manifiesto: {e}"))?;
        Ok(added)
    }

    /// Suma entradas recién descargadas al manifiesto (con el guard ya
    /// tomado por el llamador). Un mismo kind+fileName se reemplaza.
    pub async fn register_entries(
        handle: &InstanceHandle,
        guard: &crate::services::InstanceFilesGuard,
        new_entries: Vec<ContainerContentEntry>,
    ) -> Result<(), String> {
        if new_entries.is_empty() {
            return Ok(());
        }
        let mut manifest = handle.get_content_manifest().await;
        for entry in new_entries {
            if let Some(existing) = manifest
                .entries
                .iter_mut()
                .find(|e| e.kind == entry.kind && e.file_name == entry.file_name)
            {
                *existing = entry;
            } else {
                manifest.entries.push(entry);
            }
        }
        handle.set_content_manifest(manifest).await;
        guard
            .save_if_dirty()
            .await
            .map_err(|e| format!("No se pudo guardar el manifiesto: {e}"))
    }

    pub async fn remove_content(id: &str, content_id: &str, file_name: &str) -> Result<(), String> {
        let handle = InstanceManager::get()
            .get_handle(id)
            .await
            .ok_or_else(|| "Papi instancia no encontrada".to_string())?;
        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede editar el contenido mientras la Papi instancia está en ejecución"
                    .into(),
            );
        }

        let mut manifest = handle.get_content_manifest().await;
        let index = manifest
            .entries
            .iter()
            .position(|e| e.id == content_id && e.file_name == file_name)
            .ok_or_else(|| "Contenido no encontrado en el manifiesto".to_string())?;
        let entry = manifest.entries.remove(index);
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let root = store::content_root();

        tokio::task::spawn_blocking(move || {
            store::remove_entry(&game_dir, &version, &root, &entry)
        })
        .await
        .map_err(|e| format!("La tarea de borrado falló: {e}"))??;

        handle.set_content_manifest(manifest).await;
        guard
            .save_if_dirty()
            .await
            .map_err(|e| format!("No se pudo guardar el manifiesto: {e}"))
    }

    /// Aplica el manifiesto al gameDir antes de lanzar. Los problemas de
    /// contenido vuelven como warnings; un fallo de E/S al escribir el gameDir
    /// se propaga como error.
    pub async fn deploy(handle: &InstanceHandle, game_dir: PathBuf) -> Result<Vec<String>, String> {
        let manifest = handle.get_content_manifest().await;
        if manifest.entries.is_empty() {
            return Ok(Vec::new());
        }
        let version = handle.get_version().await.to_string();
        let root = store::content_root();
        // El lock se libera al salir del closure, también si el deploy falla.
        let guard = handle.try_lock_files()?;

        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let mut warnings = store::deploy(&game_dir, &version, &root, &manifest.entries)?;
            match sync_options_txt(&game_dir, &manifest.entries) {
                Ok(crate::services::options_profiles::ResourcePacksOutcome::Missing) => {
                    warn!(
                        "No hay options.txt; se omite resourcePacks en {:?}",
                        game_dir
                    );
                }
                Ok(_) => {}
                Err(e) => warnings.push(format!("No se pudo actualizar options.txt: {e}")),
            }
            Ok(warnings)
        })
        .await
        .map_err(|e| format!("La tarea de despliegue falló: {e}"))?
    }

    pub async fn list_available() -> Vec<AvailableContent> {
        let handles = InstanceManager::get().get_all_handles().await;
        let mut scans = Vec::with_capacity(handles.len());
        for handle in handles {
            scans.push(InstanceScan {
                id: handle.uuid.to_string(),
                name: handle.get_name().await.to_string(),
                game_dir: handle.get_game_dir().await,
                version: handle.get_version().await.to_string(),
                manifest: handle.get_content_manifest().await,
            });
        }
        let root = store::content_root();
        match tokio::task::spawn_blocking(move || store::scan_available(&root, scans)).await {
            Ok(content) => content,
            Err(e) => {
                warn!("No se pudo escanear el contenido disponible: {e}");
                Vec::new()
            }
        }
    }

    pub async fn registry() -> Vec<ContainerSummary> {
        let mut summaries = Vec::new();
        for handle in InstanceManager::get().get_all_handles().await {
            summaries.push(ContainerSummary::from_handle(&handle).await);
        }
        summaries.sort_by(|a, b| a.name.cmp(&b.name));
        summaries
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ContainerSummary {
    pub id: Arc<str>,
    pub name: Arc<str>,
    pub version_id: Arc<str>,
    pub game_dir: PathBuf,
    pub content_count: usize,
}

impl ContainerSummary {
    pub(crate) async fn from_handle(handle: &InstanceHandle) -> Self {
        Self {
            id: handle.uuid.clone(),
            name: handle.get_name().await,
            version_id: handle.get_version().await,
            game_dir: handle.get_game_dir().await,
            content_count: handle.get_content_manifest().await.entries.len(),
        }
    }
}
