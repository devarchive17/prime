//! Verified, transactional version changes for user-installed mods.
use super::container::{ContainerManifest, ContentKind, content_root, publish_download};
use super::instance_manager::InstanceFilesGuard;
use super::modpack::{self, Result};
use super::modpack_update::{self, ModPaths};
use super::{AddonManager, InstanceHandle, ModSource, compute_file_sha1, file_fingerprint};
use crate::commands::instance::mods::{PerFileCacheEntry, repo_path};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::path::{Path, PathBuf};

const MODRINTH_API_BASE: &str = "https://api.modrinth.com/v2";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct VersionRef {
    pub source: String,
    pub project_id: String,
    pub version_id: String,
}

#[derive(Deserialize)]
pub struct ReplaceRequest {
    pub filename: String,
    pub expected_sha1: String,
    pub target: VersionRef,
}

struct RemoteFile {
    version: VersionRef,
    filename: String,
    url: String,
    sha1: String,
    size: u64,
}

struct InstalledFile {
    filename: String,
    sha1: String,
    source: ModSource,
    ids: BTreeSet<String>,
}

fn text(value: &serde_json::Value, key: &str) -> Result<String> {
    value[key]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("Respuesta inválida: falta {key}"))
}

fn modrinth_compatible(data: &serde_json::Value, game: &zellkern::GameVersion) -> bool {
    data["game_versions"].as_array().is_some_and(|versions| {
        versions
            .iter()
            .any(|v| v.as_str() == Some(&game.mc_version))
    }) && data["loaders"].as_array().is_some_and(|loaders| {
        loaders.iter().any(|loader| {
            loader
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(game.loader.name()))
        })
    })
}

/// CurseForge reports loaders inside `game_versions`; `modules` lists JAR
/// entries instead, so it must not be used to detect the loader.
fn curseforge_compatible(
    file: &super::curseforge_api::CurseForgeFile,
    game: &zellkern::GameVersion,
) -> bool {
    file.game_versions.iter().any(|v| v == &game.mc_version)
        && file
            .game_versions
            .iter()
            .any(|v| v.eq_ignore_ascii_case(game.loader.name()))
}

async fn remote_file(version: &VersionRef, game: &zellkern::GameVersion) -> Result<RemoteFile> {
    let (filename, url, sha1, size, compatible) = match version.source.as_str() {
        "modrinth" => {
            let url = format!(
                "{}/version/{}",
                MODRINTH_API_BASE,
                urlencoding::encode(&version.version_id)
            );
            let data = crate::commands::market::get_json(&url).await?;
            if text(&data, "project_id")? != version.project_id {
                return Err("La versión no pertenece al mod seleccionado".into());
            }
            let compatible = modrinth_compatible(&data, game);
            let files = data["files"]
                .as_array()
                .ok_or("La versión no tiene archivos")?;
            let file = files
                .iter()
                .find(|f| f["primary"].as_bool() == Some(true))
                .or_else(|| files.first())
                .ok_or("La versión no tiene archivos")?;
            (
                text(file, "filename")?,
                text(file, "url")?,
                text(&file["hashes"], "sha1")?,
                file["size"].as_u64().ok_or("Falta el tamaño del mod")?,
                compatible,
            )
        }
        "curseforge" => {
            let file_id = version
                .version_id
                .parse()
                .map_err(|_| "ID de archivo CurseForge inválido")?;
            let files = super::curseforge_api::CurseForgeClient::from_settings_or_default()
                .get_mod_files(&[file_id])
                .await
                .map_err(|e| e.to_string())?;
            let file = files.first().ok_or("Versión CurseForge no disponible")?;
            if file.mod_id.map(|id| id.to_string()).as_deref() != Some(version.project_id.as_str())
            {
                return Err("La versión no pertenece al mod seleccionado".into());
            }
            (
                file.file_name.clone(),
                super::curseforge_api::curseforge_cdn_url(file.id, &file.file_name),
                file.hashes
                    .iter()
                    .find(|h| h.algo == 1)
                    .map(|h| h.value.clone())
                    .ok_or("La versión no tiene hash SHA-1")?,
                file.file_length,
                curseforge_compatible(file, game),
            )
        }
        _ => return Err("No se conoce el proveedor de este mod".into()),
    };
    crate::core::validate_filename(&filename)?;
    if !filename.to_lowercase().ends_with(".jar")
        || sha1.len() != 40
        || !sha1.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("El proveedor no devolvió un mod JAR verificable".into());
    }
    if !compatible {
        return Err(format!(
            "{filename} no es compatible con Minecraft {} / {}",
            game.mc_version,
            game.loader.name()
        ));
    }
    Ok(RemoteFile {
        version: version.clone(),
        filename,
        url,
        sha1: sha1.to_ascii_lowercase(),
        size,
    })
}

fn scan(paths: &ModPaths) -> Result<Vec<InstalledFile>> {
    let dir = modpack::checked_path(&paths.game_dir, "mods")?;
    let repo = ablage::Repo::open(repo_path(&dir));
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let filename = entry.file_name().to_string_lossy().into_owned();
        let lower = filename.to_ascii_lowercase();
        if !lower
            .strip_suffix(".disabled")
            .unwrap_or(&lower)
            .ends_with(".jar")
        {
            continue;
        }
        let path = paths.resolve(&format!("mods/{filename}"))?;
        let sha1 = compute_file_sha1(&path)?;
        let source = repo
            .get(&filename)
            .or_else(|| repo.get(&sha1))
            .and_then(|entry| PerFileCacheEntry::from_cache(&entry.data))
            .filter(|entry| entry.sha1.eq_ignore_ascii_case(&sha1))
            .map(|entry| entry.source)
            .unwrap_or(ModSource::Local);
        files.push(InstalledFile {
            filename,
            sha1,
            source,
            ids: modpack_update::mod_ids(&path),
        });
    }
    Ok(files)
}

fn ensure_own(root: &Path, filename: &str) -> Result<()> {
    let Some(pack) = modpack::load(root)? else {
        return Ok(());
    };
    let relative = format!(
        "mods/{}",
        filename.strip_suffix(".disabled").unwrap_or(filename)
    );
    if pack.needs_inventory
        || pack.files.keys().any(|p| {
            p.strip_suffix(".disabled")
                .unwrap_or(p)
                .eq_ignore_ascii_case(&relative)
        })
    {
        return Err(format!(
            "Este mod es provisto por: {}. Usá la actualización del modpack.",
            pack.name
        ));
    }
    Ok(())
}

fn plan_change(
    root: &Path,
    paths: &ModPaths,
    stage: &Path,
    request: &ReplaceRequest,
    file: &RemoteFile,
    installed: &[InstalledFile],
) -> Result<(String, BTreeMap<String, Option<PathBuf>>)> {
    let original = installed
        .iter()
        .find(|f| f.filename == request.filename)
        .ok_or("El mod original ya no existe")?;
    if !original.sha1.eq_ignore_ascii_case(&request.expected_sha1) {
        return Err(
            "El mod cambió desde que abriste sus versiones. Actualizá la lista e intentá de nuevo."
                .into(),
        );
    }
    ensure_own(root, &original.filename)?;
    if original.sha1 == file.sha1 {
        return Ok((original.filename.clone(), BTreeMap::new()));
    }
    // A user-installed copy of the same project (or of the same JAR under
    // another name) is replaced too; unrelated files are never touched.
    let ids = modpack_update::mod_ids(&stage.join(&file.filename));
    let matches: Vec<_> = installed
        .iter()
        .filter(|old| {
            old.filename == original.filename
                || (old.source.source_str() == file.version.source
                    && old.source.project_id() == Some(&file.version.project_id))
                || old.sha1 == file.sha1
                || (!ids.is_empty() && old.ids == ids)
        })
        .collect();
    for old in &matches {
        ensure_own(root, &old.filename)?;
    }
    let disabled = original.filename.ends_with(".disabled");
    let filename = if disabled {
        format!("{}.disabled", file.filename)
    } else {
        file.filename.clone()
    };
    let destination = format!("mods/{filename}");
    paths.resolve(&destination)?;
    let matched = |name: &str| matches.iter().any(|old| old.filename == name);
    if filename != original.filename
        && installed
            .iter()
            .any(|f| f.filename.eq_ignore_ascii_case(&filename) && !matched(&f.filename))
    {
        return Err(format!("Ya existe otro archivo llamado {filename}"));
    }
    let mut operations = BTreeMap::new();
    for old in matches {
        if old.filename == filename {
            continue;
        }
        if old.filename.eq_ignore_ascii_case(&filename) {
            return Err("Los nombres de archivo sólo difieren en mayúsculas".into());
        }
        operations.insert(format!("mods/{}", old.filename), None);
    }
    operations.insert(destination, Some(stage.join(&file.filename)));
    Ok((filename, operations))
}

fn cache_version(game_dir: &Path, file: &RemoteFile, installed_name: &str) -> Result<()> {
    let dir = game_dir.join("mods");
    let mut repo = ablage::Repo::open(repo_path(&dir));
    let path = dir.join(installed_name);
    if !path.is_file() || compute_file_sha1(&path)? != file.sha1 {
        return Ok(());
    }
    let metadata = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    let mut names = vec![installed_name];
    // A disabled mod keeps its metadata under the base name but is listed
    // under the `.disabled` filename.
    if installed_name.starts_with(file.filename.as_str()) && installed_name != file.filename {
        names.push(&file.filename);
    }
    let source = if file.version.source == "modrinth" {
        ModSource::Modrinth {
            project_id: file.version.project_id.clone(),
            version_id: file.version.version_id.clone(),
            slug: None,
        }
    } else {
        ModSource::CurseForge {
            project_id: file.version.project_id.clone(),
            file_id: file.version.version_id.clone(),
        }
    };
    let entry = PerFileCacheEntry {
        sha1: file.sha1.clone(),
        metadata: AddonManager::get_mod_metadata_only(&path),
        source,
        redistribution_allowed: true,
    };
    let data = postcard::to_stdvec(&entry).map_err(|e| e.to_string())?;
    for alias in names {
        repo.put(
            alias.to_string(),
            ablage::Entry {
                version: 1,
                fingerprint: file_fingerprint(
                    alias,
                    &metadata.modified().map_err(|e| e.to_string())?,
                    metadata.len(),
                ),
                data: data.clone(),
            },
        );
    }
    repo.flush().map_err(|e| e.to_string())
}

fn base_name(filename: &str) -> &str {
    filename.strip_suffix(".disabled").unwrap_or(filename)
}

/// Swaps the staged files and, if the container manages any of those mods,
/// publishes the new one. Returns the manifest to save in that case.
fn swap_files(
    root: &Path,
    paths: &ModPaths,
    version: &str,
    mut manifest: ContainerManifest,
    name: &str,
    operations: &BTreeMap<String, Option<PathBuf>>,
) -> Result<Option<ContainerManifest>> {
    modpack_update::stage_file_changes(root, Some(paths), operations)?;
    let tracked = manifest.entries.len();
    manifest.entries.retain(|entry| {
        entry.kind != ContentKind::Mod
            || !operations.keys().any(|path| {
                path.strip_prefix("mods/").map(base_name) == Some(entry.file_name.as_str())
            })
    });
    if manifest.entries.len() == tracked {
        return Ok(None);
    }
    // Blobs and manifest entries use the base name, so a disabled mod is
    // published under it and then renamed back.
    let base = base_name(name);
    let mods = paths.game_dir.join("mods");
    let rename = |from: &str, to: &str| {
        zellkern::path_security::retry_on_blocked(|| {
            std::fs::rename(mods.join(from), mods.join(to))
        })
        .map_err(|e| e.to_string())
    };
    if base != name {
        rename(name, base)?;
    }
    let mut entry = publish_download(
        &paths.game_dir,
        version,
        &paths.content_root,
        ContentKind::Mod,
        base,
        manifest.content_storage,
    )?;
    if base != name {
        rename(base, name)?;
        entry.enabled = false;
    }
    manifest.entries.push(entry);
    Ok(Some(manifest))
}

/// Files and manifest change in the same journal: otherwise the next deploy
/// would link the old version again.
async fn apply_change(
    handle: &InstanceHandle,
    guard: &InstanceFilesGuard,
    paths: &ModPaths,
    name: &str,
    mut operations: BTreeMap<String, Option<PathBuf>>,
) -> Result<()> {
    let root = handle.get_instance_dir().await;
    if root.join(modpack_update::JOURNAL_DIR).exists() {
        return Err("Hay una operación pendiente de recuperación".into());
    }
    // Journaled so that recovery cleans up a half-published disabled mod.
    if let Entry::Vacant(base) = operations.entry(format!("mods/{}", base_name(name))) {
        if std::fs::symlink_metadata(paths.game_dir.join(base.key())).is_ok() {
            return Err(format!(
                "Ya existe otro archivo llamado {}",
                base_name(name)
            ));
        }
        base.insert(None);
    }
    let version = handle.get_version().await;
    let previous = handle.get_content_manifest().await;
    let result = async {
        let (root, paths, name) = (root.clone(), paths.clone(), name.to_owned());
        let (manifest, journal_root) = (previous.clone(), root.clone());
        let updated = tokio::task::spawn_blocking(move || {
            swap_files(&root, &paths, &version, manifest, &name, &operations)
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(manifest) = updated {
            handle.set_content_manifest(manifest).await;
            guard
                .save_if_dirty()
                .await
                .map_err(|e| format!("No se pudo guardar el manifiesto: {e}"))?;
        }
        tokio::task::spawn_blocking(move || modpack_update::commit_file_changes(&journal_root))
            .await
            .map_err(|e| e.to_string())?
    }
    .await;
    let Err(error) = result else {
        return Ok(());
    };
    handle.set_content_manifest(previous).await;
    let recovery = tokio::task::spawn_blocking(move || modpack_update::recover(&root))
        .await
        .map_err(|e| e.to_string())?;
    Err(match recovery {
        Ok(()) => error,
        Err(recovery) => format!("{error}. No se pudo restaurar el respaldo: {recovery}"),
    })
}

pub async fn replace(
    handle: &InstanceHandle,
    guard: &InstanceFilesGuard,
    request: ReplaceRequest,
) -> Result<String> {
    crate::core::validate_filename(&request.filename)?;
    if request.expected_sha1.len() != 40 {
        return Err("Esperá a que se identifique el archivo instalado y actualizá la lista".into());
    }
    let root = handle.get_instance_dir().await;
    let game = zellkern::GameVersion::from_version_id(&handle.get_version().await);
    let paths = ModPaths {
        game_dir: handle.get_game_dir().await,
        content_root: content_root(),
    };
    let (snapshot_root, snapshot_paths) = (root.clone(), paths.clone());
    let original_name = request.filename.clone();
    let installed = tokio::task::spawn_blocking(move || {
        ensure_own(&snapshot_root, &original_name)?;
        scan(&snapshot_paths)
    })
    .await
    .map_err(|e| e.to_string())??;
    let file = remote_file(&request.target, &game).await?;
    let stage = tempfile::Builder::new()
        .prefix(".mod-version-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let item = aqua::DownloadItemSpec::new(
        file.url.clone(),
        stage.path().join(&file.filename),
        &file.filename,
    )
    .with_hash(&file.sha1)
    .with_size(file.size);
    let dm = aqua::DownloadManager::new(crate::core::PathManager::get().get_shared_dir());
    dm.prepare_batch(Box::new(aqua::GenericBatch::new(
        format!("mod-version-{}", handle.uuid),
        vec![item],
    )))
    .await
    .map_err(|e| e.to_string())?
    .download_all(None)
    .await
    .map_err(|e| e.to_string())?;
    let plan_paths = paths.clone();
    let (stage, file, name, operations) = tokio::task::spawn_blocking(move || {
        let path = stage.path().join(&file.filename);
        if compute_file_sha1(&path)? != file.sha1
            || std::fs::metadata(&path).map_err(|e| e.to_string())?.len() != file.size
        {
            return Err(format!(
                "La descarga de {} no coincide con su manifiesto",
                file.filename
            ));
        }
        let fresh = scan(&plan_paths)?;
        if fresh.len() != installed.len()
            || fresh.iter().any(|file| {
                !installed
                    .iter()
                    .any(|old| old.filename == file.filename && old.sha1 == file.sha1)
            })
        {
            return Err(
                "Los archivos de la instancia cambiaron durante la descarga. Volvé a intentarlo."
                    .into(),
            );
        }
        let (name, operations) =
            plan_change(&root, &plan_paths, stage.path(), &request, &file, &fresh)?;
        Ok((stage, file, name, operations))
    })
    .await
    .map_err(|e| e.to_string())??;
    if !operations.is_empty() {
        apply_change(handle, guard, &paths, &name, operations).await?;
    }
    drop(stage);
    tokio::task::spawn_blocking(move || {
        if let Err(error) = cache_version(&paths.game_dir, &file, &name) {
            tracing::warn!(%error, "Mod installed; metadata will be rebuilt");
        }
        name
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../tests/services/mod_versions.rs"]
mod tests;
