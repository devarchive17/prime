use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tracing::{info, warn};

use crate::core::{AppEvent, PathManager, emit};
use crate::services::{InstanceHandle, InstanceManager, SettingsManager, compute_file_sha1};
use std::collections::{BTreeSet, HashMap};

use super::model::{
    ContainerContentEntry, ContainerManifest, ContentKind, ContentStorage, LinkKind,
};
use super::store::{self, AvailableContent, InstanceScan, LinkMode};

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

/// Ruta lógica (`kind/file_name`) que usa el inventario del pack; la carpeta
/// física puede diferir (`texturepacks`) y no es la clave del inventario.
fn entry_pack_path(entry: &ContainerContentEntry) -> Option<String> {
    Some(format!("{}/{}", entry.kind.dir_name()?, entry.file_name))
}

/// Si el manifiesto entrante toca (borra, desactiva o cambia el sha de) una
/// entrada del pack bloqueado, devuelve el error a mostrar. La verdad es el
/// `PackState` del backend: el `pack_locked` que envíe el frontend se ignora.
pub(crate) fn protected_change_error(
    previous: &[ContainerContentEntry],
    incoming: &[ContainerContentEntry],
    state: Option<&crate::services::modpack::PackState>,
    _version: &str,
) -> Option<String> {
    let state = state?;
    for old in previous {
        let Some(path) = entry_pack_path(old) else {
            continue;
        };
        if !crate::services::modpack::is_pack_controlled(state, &path) {
            continue;
        }
        let kept = incoming.iter().any(|e| {
            e.kind == old.kind
                && e.id == old.id
                && e.file_name == old.file_name
                && e.enabled == old.enabled
        });
        if !kept {
            return Some(format!(
                "Este archivo es provisto por: {}. Haz el pack editable para modificarlo.",
                state.name
            ));
        }
    }
    None
}

/// Agrega al manifiesto las entradas adoptadas que no estén, por `kind` +
/// `file_name` sin importar mayúsculas ni que el sha haya cambiado (update).
pub(crate) fn merge_adopted_entries(
    manifest: &mut ContainerManifest,
    adopted: Vec<ContainerContentEntry>,
) -> usize {
    let mut added = 0;
    for entry in adopted {
        if manifest
            .entries
            .iter()
            .any(|e| e.kind == entry.kind && e.file_name.eq_ignore_ascii_case(&entry.file_name))
        {
            continue;
        }
        manifest.entries.push(entry);
        added += 1;
    }
    added
}

/// Un inventario legacy sin reconstruir no dice qué archivos son del pack;
/// se reconstruye (o falla claro) antes de adoptar.
pub(crate) async fn prepare_pack_state(
    root: &Path,
    state: crate::services::modpack::PackState,
) -> Result<crate::services::modpack::PackState, String> {
    if !state.needs_inventory {
        return Ok(state);
    }
    crate::services::modpack_update::restore_legacy(root, state).await
}

/// Punto único de gestión del contenido de los contenedores.
pub struct ContainerManager;

struct StorageConversionOutcome {
    source: ContentStorage,
    manifest: ContainerManifest,
}

#[derive(Debug, Clone)]
pub(crate) struct SourceContainerState {
    pub shared: bool,
    pub entries: Vec<(ContentKind, String)>,
}

impl SourceContainerState {
    fn serves(&self, entry: &ContainerContentEntry) -> bool {
        self.shared
            && self
                .entries
                .iter()
                .any(|(kind, id)| *kind == entry.kind && id == &entry.id)
    }
}

pub(crate) async fn source_states(
    handles: &[InstanceHandle],
) -> HashMap<String, SourceContainerState> {
    let mut states = HashMap::new();
    for handle in handles {
        let manifest = handle.get_content_manifest().await;
        states.insert(
            handle.uuid.to_string(),
            SourceContainerState {
                shared: manifest.content_storage == ContentStorage::Exclusive
                    && manifest.shared_with_others,
                entries: manifest
                    .entries
                    .iter()
                    .map(|entry| (entry.kind, entry.id.clone()))
                    .collect(),
            },
        );
    }
    states
}

fn apply_manifest_state(
    manifest: &mut ContainerManifest,
    root: &Path,
    game_dir: &Path,
    version: &str,
    sources: &HashMap<String, SourceContainerState>,
) {
    let storage = manifest.content_storage;
    for entry in &mut manifest.entries {
        let source_ok = entry
            .source_container_id
            .as_deref()
            .is_none_or(|id| sources.get(id).is_some_and(|source| source.serves(entry)));
        entry.broken = !source_ok || store::entry_broken(root, game_dir, version, storage, entry);
    }
}

impl ContainerManager {
    pub async fn get_manifest(id: &str) -> Result<ContainerManifest, String> {
        let manager = InstanceManager::get();
        let handle = manager
            .get_handle(id)
            .await
            .ok_or_else(|| "Contenedor no encontrado".to_string())?;
        let handles = manager.get_all_handles().await;
        Self::get_manifest_from(&handle, &handles, &store::content_root()).await
    }

    pub(crate) async fn resolved_manifest(
        handle: &InstanceHandle,
    ) -> Result<ContainerManifest, String> {
        let handles = InstanceManager::get().get_all_handles().await;
        Self::get_manifest_from(handle, &handles, &store::content_root()).await
    }

    pub async fn dependents(id: &str) -> Vec<ContainerDependent> {
        let handles = InstanceManager::get().get_all_handles().await;
        Self::dependents_from(id, &handles).await
    }

    pub(crate) async fn dependents_from(
        id: &str,
        handles: &[InstanceHandle],
    ) -> Vec<ContainerDependent> {
        let mut dependents = Vec::new();
        for handle in handles {
            if handle.uuid.as_ref() == id {
                continue;
            }
            let count = handle
                .get_content_manifest()
                .await
                .entries
                .iter()
                .filter(|entry| entry.source_container_id.as_deref() == Some(id))
                .count();
            if count > 0 {
                dependents.push(ContainerDependent {
                    id: handle.uuid.to_string(),
                    name: handle.get_name().await.to_string(),
                    count,
                });
            }
        }
        dependents.sort_by_key(|dependent| dependent.name.to_lowercase());
        dependents
    }

    pub(crate) async fn get_manifest_from(
        handle: &InstanceHandle,
        handles: &[InstanceHandle],
        root: &Path,
    ) -> Result<ContainerManifest, String> {
        let started = Instant::now();
        let mut manifest = handle.get_content_manifest().await;
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let sources = source_states(handles).await;
        for entry in &manifest.entries {
            if entry.link_kind == Some(LinkKind::Legacy) {
                warn!(
                    "Entrada legacy antigua en el manifiesto de {}; se trata como archivo suelto",
                    entry.file_name
                );
            }
        }
        apply_manifest_state(&mut manifest, root, &game_dir, &version, &sources);
        let state = crate::services::modpack::read_state(&handle.get_instance_dir().await).await?;
        for entry in &mut manifest.entries {
            entry.pack_locked = state.as_ref().is_some_and(|state| {
                entry_pack_path(entry)
                    .is_some_and(|path| crate::services::modpack::is_pack_controlled(state, &path))
            });
        }
        info!(
            instance = %handle.uuid,
            entries = manifest.entries.len(),
            elapsed_ms = %started.elapsed().as_millis(),
            "get_manifest"
        );
        Ok(manifest)
    }

    pub async fn convert_storage(id: &str, target: ContentStorage) -> Result<usize, String> {
        let handle = InstanceManager::get()
            .get_handle(id)
            .await
            .ok_or_else(|| "Contenedor no encontrado".to_string())?;
        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede convertir el contenido mientras el contenedor está en ejecución"
                    .into(),
            );
        }
        Self::convert_storage_locked(&handle, &guard, &store::content_root(), target).await
    }

    pub(crate) async fn convert_storage_locked(
        handle: &InstanceHandle,
        guard: &crate::services::instance_manager::handle::InstanceFilesGuard,
        root: &Path,
        target: ContentStorage,
    ) -> Result<usize, String> {
        let cleanup = SettingsManager::read().clean_library_on_exclusive;
        let outcome = Self::apply_storage_conversion(handle, guard, root, target).await?;
        if !cleanup
            || outcome.source != ContentStorage::Global
            || target != ContentStorage::Exclusive
        {
            return Ok(0);
        }
        Self::cleanup_library(handle, root, &outcome.manifest, None).await
    }

    #[cfg(test)]
    pub(crate) async fn convert_storage_locked_with(
        handle: &InstanceHandle,
        guard: &crate::services::instance_manager::handle::InstanceFilesGuard,
        root: &Path,
        target: ContentStorage,
        cleanup: bool,
        other_manifests: &[ContainerManifest],
    ) -> Result<usize, String> {
        let outcome = Self::apply_storage_conversion(handle, guard, root, target).await?;
        if !cleanup
            || outcome.source != ContentStorage::Global
            || target != ContentStorage::Exclusive
        {
            return Ok(0);
        }
        Self::cleanup_library(handle, root, &outcome.manifest, Some(other_manifests)).await
    }

    async fn apply_storage_conversion(
        handle: &InstanceHandle,
        guard: &crate::services::instance_manager::handle::InstanceFilesGuard,
        root: &Path,
        target: ContentStorage,
    ) -> Result<StorageConversionOutcome, String> {
        let started = Instant::now();
        let previous = handle.get_content_manifest().await;
        if previous.content_storage == target {
            return Ok(StorageConversionOutcome {
                source: previous.content_storage,
                manifest: previous,
            });
        }
        let source_storage = previous.content_storage;
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let root = root.to_path_buf();
        let mut next = previous.clone();
        let (next, conversion) = tokio::task::spawn_blocking(move || {
            let conversion = store::convert_storage(&game_dir, &version, &root, &mut next, target)?;
            Ok::<_, String>((next, conversion))
        })
        .await
        .map_err(|e| format!("La conversión falló: {e}"))??;

        let manifest = next.clone();
        handle.set_content_manifest(next).await;
        if let Err(error) = guard.save_if_dirty().await {
            let rollback = tokio::task::spawn_blocking(move || conversion.rollback())
                .await
                .map_err(|e| e.to_string())?;
            handle.set_content_manifest(previous).await;
            let manifest_rollback = guard.save_if_dirty().await;
            return Err(match (rollback, manifest_rollback) {
                (Ok(()), Ok(())) => {
                    format!("No se pudo guardar el manifiesto; la conversión se revirtió: {error}")
                }
                (rollback, manifest_rollback) => format!(
                    "No se pudo guardar el manifiesto: {error}; rollback archivos: {rollback:?}; rollback manifiesto: {manifest_rollback:?}"
                ),
            });
        }
        info!(
            instance = %handle.uuid,
            from = ?source_storage,
            to = ?target,
            elapsed_ms = %started.elapsed().as_millis(),
            "convert_storage"
        );
        Ok(StorageConversionOutcome {
            source: source_storage,
            manifest,
        })
    }

    async fn other_container_manifests(handle: &InstanceHandle) -> Vec<ContainerManifest> {
        let Some(manager) = InstanceManager::try_get() else {
            return Vec::new();
        };
        let mut manifests = Vec::new();
        for other in manager.get_all_handles().await {
            if other.uuid.as_ref() != handle.uuid.as_ref() {
                manifests.push(other.get_content_manifest().await);
            }
        }
        manifests
    }

    async fn cleanup_library(
        handle: &InstanceHandle,
        root: &Path,
        manifest: &ContainerManifest,
        other_manifests: Option<&[ContainerManifest]>,
    ) -> Result<usize, String> {
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let verify_root = root.to_path_buf();
        let verify_manifest = manifest.clone();
        let candidates = match tokio::task::spawn_blocking(move || {
            store::verify_exclusive_copies(&game_dir, &version, &verify_root, &verify_manifest)
        })
        .await
        {
            Ok(Ok(candidates)) => candidates,
            Ok(Err(error)) => {
                warn!(
                    instance = %handle.uuid,
                    %error,
                    "No se limpió la biblioteca tras convertir a exclusivo"
                );
                return Ok(0);
            }
            Err(error) => {
                warn!(
                    instance = %handle.uuid,
                    %error,
                    "No se pudo verificar las copias tras convertir a exclusivo"
                );
                return Ok(0);
            }
        };
        let others = match other_manifests {
            Some(manifests) => manifests.to_vec(),
            None => Self::other_container_manifests(handle).await,
        };
        let remove_root = root.to_path_buf();
        let result = tokio::task::spawn_blocking(move || {
            store::remove_unreferenced_blobs(&remove_root, &candidates, &others)
        })
        .await;
        match result {
            Ok(Ok(removed)) => Ok(removed),
            Ok(Err(error)) => {
                warn!(
                    instance = %handle.uuid,
                    %error,
                    "No se limpió la biblioteca tras convertir a exclusivo"
                );
                Ok(0)
            }
            Err(error) => {
                warn!(
                    instance = %handle.uuid,
                    %error,
                    "La limpieza de la biblioteca falló tras convertir a exclusivo"
                );
                Ok(0)
            }
        }
    }

    pub async fn set_manifest(id: &str, manifest: ContainerManifest) -> Result<(), String> {
        let handle = InstanceManager::get()
            .get_handle(id)
            .await
            .ok_or_else(|| "Contenedor no encontrado".to_string())?;
        Self::set_manifest_on(&handle, manifest).await
    }

    pub(crate) async fn set_manifest_on(
        handle: &InstanceHandle,
        mut manifest: ContainerManifest,
    ) -> Result<(), String> {
        manifest.validate()?;
        for entry in &mut manifest.entries {
            entry.broken = false;
            entry.pack_locked = false;
        }

        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede editar el contenido mientras el contenedor está en ejecución".into(),
            );
        }
        let previous = handle.get_content_manifest().await;
        if manifest.content_storage != previous.content_storage {
            return Err("El modo de almacenamiento solo cambia mediante conversión".into());
        }
        let version = handle.get_version().await;
        let state = crate::services::modpack::read_state(&handle.get_instance_dir().await).await?;
        if let Some(err) = protected_change_error(
            &previous.entries,
            &manifest.entries,
            state.as_ref(),
            &version,
        ) {
            return Err(err);
        }
        handle.set_content_manifest(manifest).await;
        guard
            .save_if_dirty()
            .await
            .map_err(|e| format!("No se pudo guardar el manifiesto: {e}"))
    }

    /// Adopta al manifiesto los archivos planos del pack que estén en el
    /// gameDir. Idempotente: no duplica entradas por kind + file_name.
    /// El caller debe sostener el lock de archivos (`guard`).
    pub async fn adopt_pack_content(
        handle: &InstanceHandle,
        guard: &crate::services::instance_manager::handle::InstanceFilesGuard,
    ) -> Result<(usize, Vec<String>), String> {
        Self::adopt_pack_content_at(handle, guard, &store::content_root()).await
    }

    pub(crate) async fn adopt_pack_content_at(
        handle: &InstanceHandle,
        guard: &crate::services::instance_manager::handle::InstanceFilesGuard,
        store_root: &Path,
    ) -> Result<(usize, Vec<String>), String> {
        let root = handle.get_instance_dir().await;
        let Some(state) = crate::services::modpack::read_state(&root).await? else {
            return Ok((0, Vec::new()));
        };
        let state = prepare_pack_state(&root, state).await?;
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let pack_files: BTreeSet<String> = state.files.keys().cloned().collect();
        let storage = handle.get_content_manifest().await.content_storage;
        let store_root = store_root.to_path_buf();
        let progress_id = handle.uuid.to_string();
        let (adopted, warnings) = tokio::task::spawn_blocking(move || {
            super::transfer::adopt_pack_files_with_progress(
                &game_dir,
                &version,
                &store_root,
                storage,
                &pack_files,
                &|current, total| {
                    emit(AppEvent::PackAdoptProgress {
                        id: progress_id.clone().into(),
                        current: current as u64,
                        total: total as u64,
                    });
                },
            )
        })
        .await
        .map_err(|e| e.to_string())?;
        if adopted.is_empty() {
            return Ok((0, warnings));
        }
        let mut manifest = handle.get_content_manifest().await;
        let added = merge_adopted_entries(&mut manifest, adopted);
        if added > 0 {
            handle.set_content_manifest(manifest).await;
            guard
                .save_if_dirty()
                .await
                .map_err(|e| format!("No se pudo guardar el manifiesto: {e}"))?;
        }
        Ok((added, warnings))
    }

    /// Cambia el candado del pack. Al desbloquear: restaura el inventario si
    /// falta, adopta al manifiesto y recién ahí guarda `locked=false`; si algo
    /// falla, el pack sigue como estaba. Bloquear no toca el manifiesto.
    pub async fn set_pack_locked(
        handle: &InstanceHandle,
        guard: &crate::services::instance_manager::handle::InstanceFilesGuard,
        locked: bool,
    ) -> Result<crate::services::modpack::PackState, String> {
        Self::set_pack_locked_at(handle, guard, locked, &store::content_root()).await
    }

    pub(crate) async fn set_pack_locked_at(
        handle: &InstanceHandle,
        guard: &crate::services::instance_manager::handle::InstanceFilesGuard,
        locked: bool,
        store_root: &Path,
    ) -> Result<crate::services::modpack::PackState, String> {
        let root = handle.get_instance_dir().await;
        let mut state = crate::services::modpack::read_state(&root)
            .await?
            .ok_or("La instancia no tiene modpack")?;
        let total_started = Instant::now();
        if !locked {
            if state.needs_inventory {
                let phase_started = Instant::now();
                let restored = prepare_pack_state(&root, state).await;
                info!(
                    instance = %handle.uuid,
                    phase = "restore_legacy",
                    elapsed_ms = %phase_started.elapsed().as_millis(),
                    "set_pack_locked fase"
                );
                state = restored?;
            }
            let phase_started = Instant::now();
            let adopted = Self::adopt_pack_content_at(handle, guard, store_root).await;
            info!(
                instance = %handle.uuid,
                phase = "adopt_pack_content",
                elapsed_ms = %phase_started.elapsed().as_millis(),
                "set_pack_locked fase"
            );
            adopted?;
        }
        state.locked = locked;
        let save_root = root.clone();
        let save_state = state.clone();
        let phase_started = Instant::now();
        let saved = tokio::task::spawn_blocking(move || {
            crate::services::modpack::save(&save_root, &save_state)
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|result| result);
        info!(
            instance = %handle.uuid,
            phase = "save_pack_state",
            elapsed_ms = %phase_started.elapsed().as_millis(),
            "set_pack_locked fase"
        );
        saved?;
        info!(
            instance = %handle.uuid,
            phase = "total",
            elapsed_ms = %total_started.elapsed().as_millis(),
            locked,
            "set_pack_locked fase"
        );
        Ok(state)
    }

    pub async fn add_content(
        id: &str,
        source: PathBuf,
        kind: ContentKind,
        file_name: String,
        source_container_id: Option<String>,
    ) -> Result<ContainerContentEntry, String> {
        let manager = InstanceManager::get();
        let handle = manager
            .get_handle(id)
            .await
            .ok_or_else(|| "Contenedor no encontrado".to_string())?;
        let source_container = match source_container_id.as_deref() {
            Some(source_id) => Some(
                manager
                    .get_handle(source_id)
                    .await
                    .ok_or_else(|| "El contenedor de origen no existe".to_string())?,
            ),
            None => None,
        };
        Self::add_content_on(
            &handle,
            source_container.as_ref(),
            &store::content_root(),
            source,
            kind,
            file_name,
            source_container_id,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn add_content_on(
        handle: &InstanceHandle,
        source_container: Option<&InstanceHandle>,
        root: &Path,
        source: PathBuf,
        kind: ContentKind,
        file_name: String,
        source_container_id: Option<String>,
    ) -> Result<ContainerContentEntry, String> {
        if source_container_id.is_some() {
            let source_container =
                source_container.ok_or_else(|| "El contenedor de origen no existe".to_string())?;
            if source_container.uuid.as_ref() == handle.uuid.as_ref() {
                return Err("No se puede importar contenido desde el mismo contenedor".into());
            }
            if kind == ContentKind::World {
                return Err("Los mundos no se comparten entre contenedores".into());
            }
            let source_manifest = source_container.get_content_manifest().await;
            if source_manifest.content_storage != ContentStorage::Exclusive
                || !source_manifest.shared_with_others
            {
                return Err("Este contenedor no comparte sus recursos".into());
            }
            let id = compute_file_sha1(&source)?;
            let belongs = source_manifest.entries.iter().any(|entry| {
                entry.kind == kind
                    && entry.id.eq_ignore_ascii_case(&id)
                    && entry.file_name == file_name
            });
            if !belongs {
                return Err(format!(
                    "El recurso '{}' no pertenece al contenedor de origen",
                    file_name
                ));
            }
        }

        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede editar el contenido mientras el contenedor está en ejecución".into(),
            );
        }

        let mut manifest = handle.get_content_manifest().await;
        if manifest
            .entries
            .iter()
            .any(|e| e.kind == kind && e.file_name == file_name)
        {
            return Err(format!(
                "Ya hay contenido '{}' en el manifiesto de este contenedor",
                file_name
            ));
        }
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let storage = manifest.content_storage;
        let root = root.to_path_buf();

        let mut added = {
            let (game_dir, version, root, source) =
                (game_dir.clone(), version.clone(), root.clone(), source);
            tokio::task::spawn_blocking(move || {
                store::add_entry_with_storage(
                    &game_dir,
                    &version,
                    &root,
                    &source,
                    kind,
                    file_name,
                    storage,
                    LinkMode::Native,
                )
            })
            .await
            .map_err(|e| format!("La tarea de agregado falló: {e}"))??
        };
        if source_container_id.is_some() {
            added.source_container_id = source_container_id;
        }

        manifest.entries.push(added.clone());
        handle.set_content_manifest(manifest).await;
        if let Err(e) = guard.save_if_dirty().await {
            let _ = tokio::task::spawn_blocking(move || {
                store::remove_entry_with_storage(&game_dir, &version, &root, &added, storage)
            })
            .await;
            return Err(format!("No se pudo guardar el manifiesto: {e}"));
        }
        if added.source_container_id.is_some()
            && let Some(source) = source_container
        {
            super::redownload::copy_source_cache(source, handle, kind, &added.file_name, &added.id)
                .await;
        }
        Ok(added)
    }

    pub(crate) async fn register_entries(
        handle: &InstanceHandle,
        guard: &crate::services::instance_manager::handle::InstanceFilesGuard,
        entries: Vec<ContainerContentEntry>,
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut manifest = handle.get_content_manifest().await;
        for entry in entries {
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

    pub async fn redownload_content(
        id: &str,
        content_id: Option<&str>,
        kind: ContentKind,
        file_name: &str,
    ) -> Result<(), String> {
        let handle = InstanceManager::get()
            .get_handle(id)
            .await
            .ok_or_else(|| "Contenedor no encontrado".to_string())?;
        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede editar el contenido mientras el contenedor está en ejecución".into(),
            );
        }
        let mut manifest = handle.get_content_manifest().await;
        let index = manifest
            .entries
            .iter()
            .position(|entry| {
                entry.kind == kind
                    && entry.file_name == file_name
                    && content_id.is_none_or(|id| entry.id.eq_ignore_ascii_case(id))
            })
            .ok_or_else(|| "Contenido no encontrado en el manifiesto".to_string())?;
        let entry = manifest.entries[index].clone();
        if entry.link_kind == Some(LinkKind::Legacy)
            || matches!(entry.kind, ContentKind::World | ContentKind::Unknown)
        {
            return Err("Este tipo de contenido no se puede descargar de nuevo".into());
        }
        let source = super::redownload::resolve_source(&handle, &entry)
            .await?
            .ok_or_else(|| {
                "No se pudo identificar el origen de este recurso para descargarlo de nuevo"
                    .to_string()
            })?;
        let stage = tempfile::Builder::new()
            .prefix(".content-redownload-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let downloaded = stage.path().join(&entry.file_name);
        super::redownload::download_verified(&source, &entry.id, &downloaded).await?;

        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let storage = manifest.content_storage;
        let root = store::content_root();
        let old = entry.clone();
        let remove_dir = game_dir.clone();
        let remove_version = version.clone();
        let remove_root = root.clone();
        tokio::task::spawn_blocking(move || {
            store::remove_entry_with_storage(
                &remove_dir,
                &remove_version,
                &remove_root,
                &old,
                storage,
            )
        })
        .await
        .map_err(|e| format!("La tarea de borrado falló: {e}"))??;

        let added_dir = game_dir.clone();
        let added_version = version.clone();
        let added_root = root.clone();
        let added_name = entry.file_name.clone();
        let added = tokio::task::spawn_blocking(move || {
            store::add_entry_with_storage(
                &added_dir,
                &added_version,
                &added_root,
                &downloaded,
                kind,
                added_name,
                storage,
                LinkMode::Native,
            )
        })
        .await
        .map_err(|e| format!("La tarea de agregado falló: {e}"))??;
        let mut replacement = added;
        replacement.source_container_id = None;
        replacement.enabled = entry.enabled;
        replacement.added_at = entry.added_at;
        if !entry.enabled {
            let dir = crate::services::pack_dir::physical_pack_dir(
                &version,
                kind.dir_name().unwrap_or_default(),
            );
            let normal = game_dir.join(dir).join(&entry.file_name);
            let disabled = game_dir
                .join(dir)
                .join(format!("{}.disabled", entry.file_name));
            if let Err(error) = tokio::fs::rename(&normal, &disabled).await {
                let cleanup = replacement.clone();
                let cleanup_dir = game_dir.clone();
                let cleanup_version = version.clone();
                let cleanup_root = root.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    store::remove_entry_with_storage(
                        &cleanup_dir,
                        &cleanup_version,
                        &cleanup_root,
                        &cleanup,
                        storage,
                    )
                })
                .await;
                return Err(format!("No se pudo dejar el recurso desactivado: {error}"));
            }
        }
        manifest.entries[index] = replacement;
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
            .ok_or_else(|| "Contenedor no encontrado".to_string())?;
        let guard = handle.try_lock_files()?;
        if handle.is_busy() {
            return Err(
                "No se puede editar el contenido mientras el contenedor está en ejecución".into(),
            );
        }

        let mut manifest = handle.get_content_manifest().await;
        let index = manifest
            .entries
            .iter()
            .position(|e| e.id == content_id && e.file_name == file_name)
            .ok_or_else(|| "Contenido no encontrado en el manifiesto".to_string())?;
        let entry = manifest.entries.remove(index);
        let storage = manifest.content_storage;
        let state = crate::services::modpack::read_state(&handle.get_instance_dir().await).await?;
        if let Some(state) = &state
            && let Some(path) = entry_pack_path(&entry)
            && crate::services::modpack::is_pack_controlled(state, &path)
        {
            return Err(format!(
                "Este archivo es provisto por: {}. Haz el pack editable para modificarlo.",
                state.name
            ));
        }
        let game_dir = handle.get_game_dir().await;
        let version = handle.get_version().await;
        let root = store::content_root();

        tokio::task::spawn_blocking(move || {
            store::remove_entry_with_storage(&game_dir, &version, &root, &entry, storage)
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
        let storage = manifest.content_storage;
        let version = handle.get_version().await.to_string();
        let root = store::content_root();
        // El lock se libera al salir del closure, también si el deploy falla.
        let guard = handle.try_lock_files()?;

        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let mut warnings =
                store::deploy_with_storage(&game_dir, &version, &root, &manifest.entries, storage)?;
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
        let cache_path = PathManager::get()
            .cache_subdir("container-sha1")
            .join("sha1.crep");
        match tokio::task::spawn_blocking(move || {
            store::scan_available_cached(&root, scans, &cache_path)
        })
        .await
        {
            Ok(content) => content,
            Err(e) => {
                warn!("No se pudo escanear el contenido disponible: {e}");
                Vec::new()
            }
        }
    }

    pub async fn installed_content(kind: ContentKind) -> Vec<InstalledContentItem> {
        let handles = InstanceManager::get().get_all_handles().await;
        Self::installed_content_from(&handles, &store::content_root(), kind).await
    }

    pub(crate) async fn installed_content_from(
        handles: &[InstanceHandle],
        root: &Path,
        kind: ContentKind,
    ) -> Vec<InstalledContentItem> {
        let mut items = Vec::new();
        for handle in handles {
            let Ok(manifest) = Self::get_manifest_from(handle, handles, root).await else {
                continue;
            };
            let container_id = handle.uuid.to_string();
            let container_name = handle.get_name().await.to_string();
            let storage = manifest.content_storage;
            let shared = storage == ContentStorage::Exclusive && manifest.shared_with_others;
            let game_dir = handle.get_game_dir().await;
            let version = handle.get_version().await;
            for entry in manifest.entries {
                if entry.kind != kind || entry.kind == ContentKind::World {
                    continue;
                }
                let path = store::entry_file_path(&game_dir, &version, &entry);
                items.push(InstalledContentItem {
                    container_id: container_id.clone(),
                    container_name: container_name.clone(),
                    id: entry.id,
                    file_name: entry.file_name,
                    kind: entry.kind,
                    enabled: entry.enabled,
                    storage,
                    shared,
                    broken: entry.broken,
                    source_container_id: entry.source_container_id,
                    path,
                });
            }
        }
        items.sort_by(|a, b| {
            a.container_name
                .to_lowercase()
                .cmp(&b.container_name.to_lowercase())
                .then_with(|| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()))
        });
        items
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
#[serde(rename_all = "camelCase")]
pub struct InstalledContentItem {
    pub container_id: String,
    pub container_name: String,
    pub id: String,
    pub file_name: String,
    pub kind: ContentKind,
    pub enabled: bool,
    pub storage: ContentStorage,
    pub shared: bool,
    pub broken: bool,
    pub source_container_id: Option<String>,
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContainerDependent {
    pub id: String,
    pub name: String,
    pub count: usize,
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
