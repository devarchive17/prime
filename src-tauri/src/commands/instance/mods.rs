use crate::core::errors::InstanceError;
use crate::core::event_bus;
use crate::core::validate_filename;
use crate::services::container::{ContainerManifest, ContentKind, ContentStorage, LinkKind};
use crate::services::{
    AddonManager, AddonMetaNoIcon, InstanceManager, ModSource, PackCacheEntry, PackFullCacheEntry,
    compute_file_sha1, file_fingerprint, icon_protocol, read_all_full_pack_cache,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tracing::{error, info, warn};

use super::launch::validate_uuid;

#[derive(serde::Serialize)]
pub struct ModDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_revision: Option<String>,
    pub name: String,
    pub filename: String,
    pub version: Option<String>,
    pub description: Option<String>,
    pub authors: Option<Vec<String>>,
    pub icon: Option<String>,
    pub enabled: bool,
    pub sha1: String,
    pub file_size: u64,
    pub source: String,
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub slug: Option<String>,
    pub redistribution_allowed: bool,
    pub pack_name: Option<String>,
    pub pack_locked: bool,
    pub pack_modified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<ContentStorage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_container_id: Option<String>,
    pub broken: bool,
}

fn apply_storage(manifest: &ContainerManifest, kind: ContentKind, mods: &mut [ModDto]) {
    for item in mods {
        let base = item
            .filename
            .strip_suffix(".disabled")
            .unwrap_or(&item.filename);
        let entry = manifest.entries.iter().find(|entry| {
            entry.kind == kind
                && (entry.file_name == base
                    || (!item.sha1.is_empty() && entry.id.eq_ignore_ascii_case(&item.sha1)))
        });
        item.storage = entry.and_then(|entry| match entry.link_kind {
            None | Some(LinkKind::Legacy) => None,
            Some(LinkKind::Copy) if manifest.content_storage == ContentStorage::Exclusive => {
                Some(ContentStorage::Exclusive)
            }
            Some(_) => Some(ContentStorage::Global),
        });
        item.source_container_id = entry.and_then(|entry| entry.source_container_id.clone());
        item.broken = entry.is_some_and(|entry| entry.broken);
    }
}

async fn annotate_pack_inventory(
    instance_dir: &Path,
    subdir: &str,
    mut mods: Vec<ModDto>,
) -> Result<Vec<ModDto>, String> {
    crate::services::modpack::annotate_mods(instance_dir, subdir, &mut mods)
        .await
        .inspect_err(|e| {
            error!(
                "Failed to annotate pack inventory in {:?}/{}: {}",
                instance_dir, subdir, e
            );
        })?;
    Ok(mods)
}

/// Per-file entry in ablage, keyed by filename
/// NOTA: Sin icon — se busca aparte via AddonManager::get_mod_icon()
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerFileCacheEntry {
    pub sha1: String,
    pub metadata: Option<AddonMetaNoIcon>,
    pub source: ModSource,
    pub redistribution_allowed: bool,
}

impl PerFileCacheEntry {
    /// postcard no tolera campos ausentes (`serde(default)` no aplica): las
    /// entradas anteriores a `redistribution_allowed` se leen con su forma
    /// original para no perder el proyecto de los mods de CurseForge.
    pub fn from_cache(data: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Legacy {
            sha1: String,
            metadata: Option<AddonMetaNoIcon>,
            source: ModSource,
        }

        postcard::from_bytes(data).ok().or_else(|| {
            let old: Legacy = postcard::from_bytes(data).ok()?;
            Some(Self {
                sha1: old.sha1,
                metadata: old.metadata,
                source: old.source,
                redistribution_allowed: true,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct ModrinthVersionEntry {
    pub id: String,
    pub project_id: String,
}

const MODRINTH_API: &str = "https://api.modrinth.com/v2";

pub(crate) fn repo_path(mods_dir: &Path) -> PathBuf {
    mods_dir.join(".mod_cache.crep")
}

fn is_hidden_or_crep(filename: &str) -> bool {
    filename.starts_with('.') || filename.ends_with(".crep")
}

/// Preserve a non-Local source that was saved during a market install
/// so the frontend can still match the file with a remote project.
fn preserve_pack_source(entry: &mut PackFullCacheEntry, repo: &ablage::Repo, filename: &str) {
    if !matches!(entry.source, ModSource::Local) {
        return;
    }
    let Some(data) = repo.get(filename).map(|e| e.data.clone()) else {
        return;
    };
    if let Ok(prev) = postcard::from_bytes::<PackFullCacheEntry>(&data) {
        entry.source = prev.source;
    } else if let Ok(prev) = postcard::from_bytes::<PackCacheEntry>(&data) {
        entry.source = prev.source;
    }
}

#[tauri::command]
pub async fn get_instance_mods(
    id: String,
    include_icons: Option<bool>,
) -> Result<Vec<ModDto>, String> {
    let started = std::time::Instant::now();
    let (instance_dir, mods) = list_instance_mods(&id, include_icons.unwrap_or(true)).await?;
    let mods = annotate_pack_inventory(&instance_dir, "mods", mods).await?;
    info!(
        instance = %id,
        mods = mods.len(),
        elapsed_ms = %started.elapsed().as_millis(),
        "get_instance_mods"
    );
    Ok(mods)
}

/// Mods of an instance straight from the catalog, without the pack metadata that
/// the market listing needs.
pub(crate) async fn list_instance_mods(
    id: &str,
    include_icons: bool,
) -> Result<(PathBuf, Vec<ModDto>), String> {
    if let Err(e) = validate_uuid(id) {
        warn!("{}", e);
        return Err(e);
    }
    let Some(handle) = InstanceManager::get().get_handle(id).await else {
        warn!("Instancia {} no encontrada para listar mods", id);
        return Err(InstanceError::NotFound.to_string());
    };

    let instance_dir = handle.get_instance_dir().await;
    let mods_dir = handle.get_game_dir().await.join("mods");
    let mut mods =
        super::mod_catalog::list(id.to_string(), mods_dir, include_icons, handle.clone()).await;
    let manifest = crate::services::container::ContainerManager::resolved_manifest(&handle).await?;
    apply_storage(&manifest, ContentKind::Mod, &mut mods);
    Ok((instance_dir, mods))
}

pub(crate) async fn resolve_modrinth_hashes(
    hashes: &[String],
) -> Result<HashMap<String, ModrinthVersionEntry>, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent(concat!("CubicLauncher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

    let body = serde_json::json!({
        "hashes": hashes,
        "algorithm": "sha1",
    });

    let resp = client
        .post(format!("{}/version_files", MODRINTH_API))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Modrinth API request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Modrinth API returned {}", resp.status()));
    }

    let result: HashMap<String, ModrinthVersionEntry> = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse Modrinth response: {}", e))?;

    Ok(result)
}

#[tauri::command]
pub async fn toggle_instance_mod(id: String, filename: String, enable: bool) -> Result<(), String> {
    validate_uuid(&id)?;
    info!(
        "Cambiando estado del mod '{}' en instancia {}: enable={}",
        filename, id, enable
    );
    let manager = InstanceManager::get();
    let Some(handle) = manager.get_handle(&id).await else {
        error!("Instancia {} no encontrada para toggle mod", id);
        return Err(InstanceError::NotFound.to_string());
    };

    let _files_guard = handle.try_lock_files()?;
    if handle.is_busy() {
        error!("Intento de toggle mod en instancia ocupada {}", id);
        return Err(InstanceError::Busy.to_string());
    }

    validate_filename(&filename)?;

    let instance_dir = handle.get_instance_dir().await;
    let game_dir = handle.get_game_dir().await;
    let counterpart = filename
        .strip_suffix(".disabled")
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}.disabled", filename));
    crate::services::modpack::ensure_paths_mutable(
        &instance_dir,
        &[
            format!("mods/{}", filename),
            format!("mods/{}", counterpart),
        ],
    )
    .await?;
    let previous_manifest = handle.get_content_manifest().await;
    let mut manifest = previous_manifest.clone();
    let renamed_to = rename_mod_file(&game_dir, &filename, enable)?;
    if set_manifest_mod_enabled(&mut manifest, &filename, enable) {
        handle.set_content_manifest(manifest).await;
        if let Err(error) = _files_guard.save_if_dirty().await {
            let rollback = if renamed_to == filename {
                Ok(renamed_to)
            } else {
                rename_mod_file(&game_dir, &renamed_to, !enable)
            };
            handle.set_content_manifest(previous_manifest).await;
            return match rollback {
                Ok(_) => Err(format!("No se pudo guardar el manifiesto: {error}")),
                Err(rollback_error) => Err(format!(
                    "No se pudo guardar el manifiesto: {error}; tampoco se pudo revertir el archivo: {rollback_error}"
                )),
            };
        }
    }
    Ok(())
}

fn set_manifest_mod_enabled(
    manifest: &mut ContainerManifest,
    filename: &str,
    enabled: bool,
) -> bool {
    let filename = filename.strip_suffix(".disabled").unwrap_or(filename);
    let Some(entry) = manifest
        .entries
        .iter_mut()
        .find(|entry| entry.kind == ContentKind::Mod && entry.file_name == filename)
    else {
        return false;
    };
    entry.enabled = enabled;
    true
}

/// Renombra el archivo en `<game_dir>/mods` agregando/quitando `.disabled`.
/// El game_dir resuelto manda: con gameDir propio el mod vive ahí, no en
/// la carpeta de la instancia.
fn rename_mod_file(game_dir: &Path, filename: &str, enable: bool) -> Result<String, String> {
    let mods_dir = game_dir.join("mods");
    let file_path = mods_dir.join(filename);
    if !file_path.exists() {
        return Err(InstanceError::ModNotFound.to_string());
    }

    let is_currently_disabled = filename.ends_with(".disabled");
    let renamed_to = if enable && is_currently_disabled {
        let new_filename = filename
            .strip_suffix(".disabled")
            .ok_or_else(|| InstanceError::FilenameParse.to_string())?;
        let new_path = mods_dir.join(new_filename);
        std::fs::rename(&file_path, &new_path).map_err(|e| e.to_string())?;
        info!("Mod '{}' habilitado en {:?}", new_filename, game_dir);
        new_filename.to_string()
    } else if !enable && !is_currently_disabled {
        let new_filename = format!("{}.disabled", filename);
        let new_path = mods_dir.join(&new_filename);
        std::fs::rename(&file_path, &new_path).map_err(|e| e.to_string())?;
        info!("Mod '{}' deshabilitado en {:?}", filename, game_dir);
        new_filename
    } else {
        filename.to_string()
    };
    Ok(renamed_to)
}

#[tauri::command]
pub async fn get_instance_resourcepacks(id: String) -> Result<Vec<ModDto>, String> {
    if let Err(e) = validate_uuid(&id) {
        warn!("{}", e);
        return Err(e);
    }
    let manager = InstanceManager::get();
    let Some(handle) = manager.get_handle(&id).await else {
        warn!("Instancia {} no encontrada para listar resourcepacks", id);
        return Err(InstanceError::NotFound.to_string());
    };

    let instance_dir = handle.get_instance_dir().await;
    let manifest = crate::services::container::ContainerManager::resolved_manifest(&handle).await?;
    let version = handle.get_version().await;
    let pack_dir = crate::services::pack_dir::physical_pack_dir(&version, "resourcepacks");
    if !handle.is_busy()
        && let Ok(_files_guard) = handle.try_lock_files()
    {
        crate::services::pack_dir::migrate_legacy_packs(&instance_dir, &version).await?;
    }
    let resourcepacks_dir = instance_dir.join(pack_dir);

    struct FileEntry {
        path: PathBuf,
        filename: String,
        size: u64,
        fingerprint: u64,
    }

    let entries = tokio::task::spawn_blocking({
        let d = resourcepacks_dir.clone();
        move || -> Vec<FileEntry> {
            let dir = match std::fs::read_dir(&d) {
                Ok(d) => d,
                Err(_) => return Vec::new(),
            };
            dir.flatten()
                .filter_map(|e| {
                    let path = e.path();
                    if !path.is_file() {
                        return None;
                    }
                    let filename = path.file_name()?.to_string_lossy().to_string();
                    if is_hidden_or_crep(&filename) {
                        return None;
                    }
                    let meta = std::fs::metadata(&path).ok()?;
                    let mtime = meta.modified().ok()?;
                    let size = meta.len();
                    let fingerprint = file_fingerprint(&filename, &mtime, size);
                    Some(FileEntry {
                        path,
                        filename,
                        size,
                        fingerprint,
                    })
                })
                .collect()
        }
    })
    .await
    .unwrap_or_default();

    if entries.is_empty() {
        let mut packs = annotate_pack_inventory(&instance_dir, pack_dir, Vec::new()).await?;
        apply_storage(&manifest, ContentKind::ResourcePack, &mut packs);
        return Ok(packs);
    }

    let dir_clone = entries[0].path.parent().unwrap().to_path_buf();
    let cache_path = crate::services::pack_cache_path_custom(&dir_clone);

    let global_fp: u64 = crate::services::pack_cache_fingerprint(
        entries.iter().fold(0, |acc, e| acc ^ e.fingerprint),
    );

    if ablage::Repo::check_global_fingerprint(&cache_path, global_fp) {
        let cache = read_all_full_pack_cache(&dir_clone);
        let icon_kind = "resourcepacks";
        let mut resourcepacks: Vec<ModDto> = entries
            .into_iter()
            .map(|e| {
                let revision = e.fingerprint.to_string();
                let cached = cache.get(&e.filename);
                match cached {
                    Some(entry) => {
                        let (md_name, md_desc) = entry
                            .metadata
                            .as_ref()
                            .map(|m| (m.name.clone(), m.description.clone()))
                            .unwrap_or_else(|| (e.filename.clone(), None));
                        let icon = entry.icon.as_ref().map(|_| {
                            icon_protocol::url(&id, icon_kind, &e.filename, Some(&revision))
                        });
                        ModDto {
                            pack_name: None,
                            pack_locked: false,
                            pack_modified: false,
                            storage: None,
                            source_container_id: None,
                            broken: false,
                            icon_revision: Some(revision),
                            name: md_name,
                            filename: e.filename,
                            version: entry.metadata.as_ref().and_then(|m| m.version.clone()),
                            description: md_desc,
                            authors: entry.metadata.as_ref().and_then(|m| m.authors.clone()),
                            icon,
                            enabled: true,
                            sha1: entry.sha1.clone(),
                            file_size: e.size,
                            source: entry.source.source_str().to_string(),
                            project_id: entry.source.project_id().map(|s| s.to_string()),
                            version_id: entry.source.version_id().map(str::to_owned),
                            slug: entry.source.slug().map(|s| s.to_string()),
                            redistribution_allowed: true,
                        }
                    }
                    None => ModDto {
                        pack_name: None,
                        pack_locked: false,
                        pack_modified: false,
                        storage: None,
                        source_container_id: None,
                        broken: false,
                        icon_revision: Some(revision),
                        name: e.filename.clone(),
                        filename: e.filename,
                        version: None,
                        description: None,
                        authors: None,
                        icon: None,
                        enabled: true,
                        sha1: String::new(),
                        file_size: e.size,
                        source: "local".to_string(),
                        project_id: None,
                        version_id: None,
                        slug: None,
                        redistribution_allowed: true,
                    },
                }
            })
            .collect();
        resourcepacks.sort_by_key(|a| a.name.to_lowercase());
        info!(
            "{} resourcepacks cargados desde cache en instancia {}",
            resourcepacks.len(),
            id
        );
        let mut packs = annotate_pack_inventory(&instance_dir, pack_dir, resourcepacks).await?;
        apply_storage(&manifest, ContentKind::ResourcePack, &mut packs);
        return Ok(packs);
    }

    // Cache miss: return minimal, enrich in background
    let minimal: Vec<ModDto> = entries
        .iter()
        .map(|e| ModDto {
            pack_name: None,
            pack_locked: false,
            pack_modified: false,
            storage: None,
            source_container_id: None,
            broken: false,
            icon_revision: None,
            name: e.filename.clone(),
            filename: e.filename.clone(),
            version: None,
            description: None,
            authors: None,
            icon: None,
            enabled: true,
            sha1: String::new(),
            file_size: e.size,
            source: "local".to_string(),
            project_id: None,
            version_id: None,
            slug: None,
            redistribution_allowed: true,
        })
        .collect();

    info!(
        "{} resourcepacks listados (minimal) en instancia {} — enriqueciendo en background",
        minimal.len(),
        id
    );

    let id2 = id.clone();
    let cache_path2 = cache_path.clone();
    let pack_dir_task = pack_dir.to_string();
    tokio::spawn(async move {
        let handles: Vec<_> = entries
            .into_iter()
            .map(|e| {
                let path = e.path.clone();
                let filename = e.filename.clone();
                let fingerprint = e.fingerprint;
                tokio::task::spawn_blocking(move || -> (String, u64, PackFullCacheEntry) {
                    let sha1 = compute_file_sha1(&path).unwrap_or_default();
                    let (meta, icon) = AddonManager::get_resourcepack_info_full(&path);
                    let icon_str = icon.map(|s| (*s).clone());
                    let entry = PackFullCacheEntry {
                        sha1: sha1.clone(),
                        metadata: meta,
                        icon: icon_str,
                        source: ModSource::Local,
                    };
                    (filename, fingerprint, entry)
                })
            })
            .collect();

        let mut results: Vec<_> = futures::future::join_all(handles)
            .await
            .into_iter()
            .filter_map(|r| r.ok())
            .collect();

        let Ok(_files_guard) = handle.try_lock_files() else {
            return;
        };
        if handle.get_instance_dir().await.join(&pack_dir_task) != resourcepacks_dir {
            return;
        }
        let mut repo = ablage::Repo::open(&cache_path2);
        for (filename, fingerprint, entry) in &mut results {
            preserve_pack_source(entry, &repo, filename);
            if let Ok(data) = postcard::to_stdvec(entry) {
                repo.put(
                    filename.clone(),
                    ablage::Entry {
                        version: 1,
                        fingerprint: *fingerprint,
                        data,
                    },
                );
            }
        }
        repo.put(
            "__global",
            ablage::Entry {
                version: 1,
                fingerprint: global_fp,
                data: global_fp.to_le_bytes().to_vec(),
            },
        );
        let _ = repo.flush();

        event_bus::emit(event_bus::AppEvent::ResourcepacksEnriched { id: id2.into() });
    });

    let mut packs = annotate_pack_inventory(&instance_dir, pack_dir, minimal).await?;
    apply_storage(&manifest, ContentKind::ResourcePack, &mut packs);
    Ok(packs)
}

#[tauri::command]
pub async fn get_instance_shaderpacks(id: String) -> Result<Vec<ModDto>, String> {
    if let Err(e) = validate_uuid(&id) {
        warn!("{}", e);
        return Err(e);
    }
    let manager = InstanceManager::get();
    let Some(handle) = manager.get_handle(&id).await else {
        warn!("Instancia {} no encontrada para listar shaderpacks", id);
        return Err(InstanceError::NotFound.to_string());
    };

    let instance_dir = handle.get_instance_dir().await;
    let manifest = crate::services::container::ContainerManager::resolved_manifest(&handle).await?;
    let shaderpacks_dir = instance_dir.join("shaderpacks");

    struct FileEntry {
        path: PathBuf,
        filename: String,
        size: u64,
        fingerprint: u64,
    }

    let entries = tokio::task::spawn_blocking({
        let d = shaderpacks_dir.clone();
        move || -> Vec<FileEntry> {
            let dir = match std::fs::read_dir(&d) {
                Ok(d) => d,
                Err(_) => return Vec::new(),
            };
            dir.flatten()
                .filter_map(|e| {
                    let path = e.path();
                    if !path.is_file() {
                        return None;
                    }
                    let filename = path.file_name()?.to_string_lossy().to_string();
                    if is_hidden_or_crep(&filename) {
                        return None;
                    }
                    let file_name_lower = filename.to_lowercase();
                    if !(file_name_lower.ends_with(".zip")
                        || file_name_lower.ends_with(".zip.disabled"))
                    {
                        return None;
                    }
                    let meta = std::fs::metadata(&path).ok()?;
                    let mtime = meta.modified().ok()?;
                    let size = meta.len();
                    let fingerprint = file_fingerprint(&filename, &mtime, size);
                    Some(FileEntry {
                        path,
                        filename,
                        size,
                        fingerprint,
                    })
                })
                .collect()
        }
    })
    .await
    .unwrap_or_default();

    if entries.is_empty() {
        let mut packs = annotate_pack_inventory(&instance_dir, "shaderpacks", Vec::new()).await?;
        apply_storage(&manifest, ContentKind::ShaderPack, &mut packs);
        return Ok(packs);
    }

    let dir_clone = entries[0].path.parent().unwrap().to_path_buf();
    let cache_path = crate::services::pack_cache_path_custom(&dir_clone);

    let global_fp: u64 = crate::services::pack_cache_fingerprint(
        entries.iter().fold(0, |acc, e| acc ^ e.fingerprint),
    );

    if ablage::Repo::check_global_fingerprint(&cache_path, global_fp) {
        let cache = read_all_full_pack_cache(&dir_clone);
        let icon_kind = "shaderpacks";
        let mut shaderpacks: Vec<ModDto> = entries
            .into_iter()
            .map(|e| {
                let revision = e.fingerprint.to_string();
                let cached = cache.get(&e.filename);
                match cached {
                    Some(entry) => {
                        let (md_name, md_desc) = entry
                            .metadata
                            .as_ref()
                            .map(|m| (m.name.clone(), m.description.clone()))
                            .unwrap_or_else(|| (e.filename.clone(), None));
                        let icon = entry.icon.as_ref().map(|_| {
                            icon_protocol::url(&id, icon_kind, &e.filename, Some(&revision))
                        });
                        ModDto {
                            pack_name: None,
                            pack_locked: false,
                            pack_modified: false,
                            storage: None,
                            source_container_id: None,
                            broken: false,
                            icon_revision: Some(revision),
                            name: md_name,
                            filename: e.filename,
                            version: entry.metadata.as_ref().and_then(|m| m.version.clone()),
                            description: md_desc,
                            authors: entry.metadata.as_ref().and_then(|m| m.authors.clone()),
                            icon,
                            enabled: true,
                            sha1: entry.sha1.clone(),
                            file_size: e.size,
                            source: entry.source.source_str().to_string(),
                            project_id: entry.source.project_id().map(|s| s.to_string()),
                            version_id: entry.source.version_id().map(str::to_owned),
                            slug: entry.source.slug().map(|s| s.to_string()),
                            redistribution_allowed: true,
                        }
                    }
                    None => ModDto {
                        pack_name: None,
                        pack_locked: false,
                        pack_modified: false,
                        storage: None,
                        source_container_id: None,
                        broken: false,
                        icon_revision: Some(revision),
                        name: e.filename.clone(),
                        filename: e.filename,
                        version: None,
                        description: None,
                        authors: None,
                        icon: None,
                        enabled: true,
                        sha1: String::new(),
                        file_size: e.size,
                        source: "local".to_string(),
                        project_id: None,
                        version_id: None,
                        slug: None,
                        redistribution_allowed: true,
                    },
                }
            })
            .collect();
        shaderpacks.sort_by_key(|a| a.name.to_lowercase());
        info!(
            "{} shaderpacks cargados desde cache en instancia {}",
            shaderpacks.len(),
            id
        );
        let mut packs = annotate_pack_inventory(&instance_dir, "shaderpacks", shaderpacks).await?;
        apply_storage(&manifest, ContentKind::ShaderPack, &mut packs);
        return Ok(packs);
    }

    // Cache miss: return minimal, enrich in background
    let minimal: Vec<ModDto> = entries
        .iter()
        .map(|e| ModDto {
            pack_name: None,
            pack_locked: false,
            pack_modified: false,
            storage: None,
            source_container_id: None,
            broken: false,
            icon_revision: None,
            name: e.filename.clone(),
            filename: e.filename.clone(),
            version: None,
            description: None,
            authors: None,
            icon: None,
            enabled: true,
            sha1: String::new(),
            file_size: e.size,
            source: "local".to_string(),
            project_id: None,
            version_id: None,
            slug: None,
            redistribution_allowed: true,
        })
        .collect();

    info!(
        "{} shaderpacks listados (minimal) en instancia {} — enriqueciendo en background",
        minimal.len(),
        id
    );

    let id2 = id.clone();
    let cache_path2 = cache_path.clone();
    tokio::spawn(async move {
        let handles: Vec<_> = entries
            .into_iter()
            .map(|e| {
                let path = e.path.clone();
                let filename = e.filename.clone();
                let fingerprint = e.fingerprint;
                tokio::task::spawn_blocking(move || -> (String, u64, PackFullCacheEntry) {
                    let sha1 = compute_file_sha1(&path).unwrap_or_default();
                    let (meta, icon) = AddonManager::get_shaderpack_info_full(&path);
                    let icon_str = icon.map(|s| (*s).clone());
                    let entry = PackFullCacheEntry {
                        sha1: sha1.clone(),
                        metadata: meta,
                        icon: icon_str,
                        source: ModSource::Local,
                    };
                    (filename, fingerprint, entry)
                })
            })
            .collect();

        let mut results: Vec<_> = futures::future::join_all(handles)
            .await
            .into_iter()
            .filter_map(|r| r.ok())
            .collect();

        let Ok(_files_guard) = handle.try_lock_files() else {
            return;
        };
        if handle.get_instance_dir().await.join("shaderpacks") != shaderpacks_dir {
            return;
        }
        let mut repo = ablage::Repo::open(&cache_path2);
        for (filename, fingerprint, entry) in &mut results {
            preserve_pack_source(entry, &repo, filename);
            if let Ok(data) = postcard::to_stdvec(entry) {
                repo.put(
                    filename.clone(),
                    ablage::Entry {
                        version: 1,
                        fingerprint: *fingerprint,
                        data,
                    },
                );
            }
        }
        repo.put(
            "__global",
            ablage::Entry {
                version: 1,
                fingerprint: global_fp,
                data: global_fp.to_le_bytes().to_vec(),
            },
        );
        let _ = repo.flush();

        event_bus::emit(event_bus::AppEvent::ShaderpacksEnriched { id: id2.into() });
    });

    let mut packs = annotate_pack_inventory(&instance_dir, "shaderpacks", minimal).await?;
    apply_storage(&manifest, ContentKind::ShaderPack, &mut packs);
    Ok(packs)
}

#[cfg(test)]
#[path = "../../tests/commands/instance/mods.rs"]
mod tests;
