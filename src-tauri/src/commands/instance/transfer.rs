use super::launch::validate_uuid;
use crate::core::PathManager;
use crate::services::container::transfer::{
    self, Detected, FolderSwap, LegacyExportInput, TransferFormat, TransferPreview, TransferResult,
};
use crate::services::container::{
    ContainerContentEntry, ContainerManifest, ContentStorage, content_root,
};
use crate::services::{InstanceFilesGuard, InstanceHandle, InstanceManager, minecraft_jar};
use std::path::{Path, PathBuf};

async fn get_handle(id: &str) -> Result<InstanceHandle, String> {
    validate_uuid(id)?;
    InstanceManager::get()
        .get_handle(id)
        .await
        .ok_or_else(|| "Contenedor no encontrado".to_string())
}

fn loader_mismatch(detected: &Detected, container_version: &str) -> bool {
    let game = zellkern::GameVersion::from_version_id(container_version);
    let mc_mismatch = detected
        .mc_version
        .as_ref()
        .is_some_and(|mc| mc != &game.mc_version);
    let loader_mismatch = detected
        .loader
        .as_ref()
        .is_some_and(|loader| !loader.eq_ignore_ascii_case(game.loader.name()));
    mc_mismatch || loader_mismatch
}

#[tauri::command]
pub async fn preview_container_transfer(
    id: String,
    path: String,
) -> Result<TransferPreview, String> {
    let handle = get_handle(&id).await?;
    let detected = transfer::detect(Path::new(&path))?;
    let container_version = handle.get_version().await.to_string();
    let game_dir = handle.get_game_dir().await;
    let manifest = handle.get_content_manifest().await;
    let existing_files = transfer::count_existing_files(&game_dir);
    Ok(TransferPreview {
        format: detected.format.as_str().into(),
        name: detected.name.clone(),
        version: detected.version.clone(),
        mc_version: detected.mc_version.clone(),
        loader: detected.loader.clone(),
        mismatch: loader_mismatch(&detected, &container_version),
        container_version,
        has_existing: !manifest.entries.is_empty() || existing_files > 0,
        existing_files,
    })
}

#[tauri::command]
pub async fn import_container_transfer(id: String, path: String) -> Result<TransferResult, String> {
    let handle = get_handle(&id).await?;
    let guard = handle.try_lock_files()?;
    if handle.is_busy() {
        return Err("No se puede importar mientras el contenedor está en ejecución".into());
    }
    let detected = transfer::detect(Path::new(&path))?;
    let game_dir = handle.get_game_dir().await;
    let instance_dir = handle.get_instance_dir().await;
    let version = handle.get_version().await.to_string();
    let root = content_root();
    let zip_path = PathBuf::from(&path);

    let (outcome, swap) = match detected.format {
        TransferFormat::Legacy => {
            let (game_dir, version, root, zip_path) = (
                game_dir.clone(),
                version.clone(),
                root.clone(),
                zip_path.clone(),
            );
            tokio::task::spawn_blocking(move || {
                transfer::import_legacy_zip(&zip_path, &game_dir, &version, &root)
            })
            .await
            .map_err(|e| format!("La importación falló: {e}"))??
        }
        TransferFormat::Mrpack | TransferFormat::CurseForge => {
            import_modpack(detected.format, &zip_path, &game_dir, &version, &root).await?
        }
    };

    let mut warnings = outcome.warnings;

    // El contenido nuevo reemplaza al anterior: manifiesto limpio, parches del
    // JAR anteriores fuera y, si venía de Legacy, también el registro de modpack.
    let old_jar = handle.get_minecraft_jar().await;
    let jar_files: Vec<PathBuf> = old_jar
        .files()
        .map(|f| instance_dir.join(minecraft_jar::INPUT_DIR).join(&f.file))
        .collect();
    publish_content(&handle, &guard, outcome.entries.clone(), swap).await?;
    match handle
        .save_minecraft_jar(minecraft_jar::MinecraftJarConfig::default())
        .await
    {
        Ok(()) => {
            for file in jar_files {
                let _ = std::fs::remove_file(file);
            }
        }
        Err(e) => warnings.push(format!(
            "No se pudieron limpiar los parches de Minecraft.jar anteriores: {e}"
        )),
    }

    if detected.format == TransferFormat::Legacy {
        for name in [crate::services::modpack::STATE_FILE, "upstream.json"] {
            let _ = tokio::fs::remove_file(instance_dir.join(name)).await;
        }
    } else if let Err(e) = crate::services::modpack::record_install(
        &instance_dir,
        &zip_path,
        "local",
        None,
        None,
        None,
    )
    .await
    {
        warnings.push(format!("No se pudo registrar el modpack: {e}"));
    }

    Ok(TransferResult {
        adopted: outcome.entries.len(),
        warnings,
    })
}

/// Guarda el manifiesto nuevo y solo entonces descarta el contenido anterior.
/// Si no se puede guardar, contenedor y archivos quedan como estaban.
async fn publish_content(
    handle: &InstanceHandle,
    guard: &InstanceFilesGuard,
    entries: Vec<ContainerContentEntry>,
    swap: FolderSwap,
) -> Result<(), String> {
    let previous = handle.get_content_manifest().await;
    handle
        .set_content_manifest(ContainerManifest {
            schema_version: ContainerManifest::default().schema_version,
            content_storage: ContentStorage::Exclusive,
            shared_with_others: false,
            entries,
        })
        .await;
    if let Err(e) = guard.save_if_dirty().await {
        handle.set_content_manifest(previous).await;
        swap.rollback()?;
        return Err(format!("No se pudo guardar el contenedor: {e}"));
    }
    swap.commit()
}

async fn import_modpack(
    format: TransferFormat,
    zip_path: &Path,
    game_dir: &Path,
    version: &str,
    root: &Path,
) -> Result<(transfer::AdoptOutcome, FolderSwap), String> {
    let shared_dir = PathManager::get().get_shared_dir();
    let mut swap = FolderSwap::new(game_dir)?;
    if let Err(e) = swap.clear() {
        let _ = swap.rollback();
        return Err(e);
    }
    let install = match format {
        TransferFormat::Mrpack => {
            cubrinth::mrpack::install_mrpack(zip_path, game_dir, &shared_dir, None)
                .await
                .map(|_| ())
                .map_err(|e| format!("No se pudo instalar el modpack: {e}"))
        }
        _ => crate::services::curseforge_modpack::install_curseforge_modpack(
            zip_path,
            game_dir,
            &shared_dir,
            None,
            None,
        )
        .await
        .map(|_| ())
        .map_err(|e| format!("No se pudo instalar el modpack: {e}")),
    };
    if let Err(e) = install {
        let _ = swap.rollback();
        return Err(e);
    }
    let game_dir_buf = game_dir.to_path_buf();
    let version_buf = version.to_string();
    let root_buf = root.to_path_buf();
    let (entries, warnings) = tokio::task::spawn_blocking(move || {
        transfer::adopt_flat_content_with_storage(
            &game_dir_buf,
            &version_buf,
            &root_buf,
            ContentStorage::Exclusive,
        )
    })
    .await
    .map_err(|e| format!("La adopción de contenido falló: {e}"))?;
    Ok((transfer::AdoptOutcome { entries, warnings }, swap))
}

#[tauri::command]
pub async fn export_container_legacy_zip(id: String, dest: String) -> Result<String, String> {
    let handle = get_handle(&id).await?;
    let guard = handle.try_lock_files()?;
    if handle.is_busy() {
        return Err("No se puede exportar mientras el contenedor está en ejecución".into());
    }
    let input = LegacyExportInput {
        game_dir: handle.get_game_dir().await,
        manifest: handle.get_content_manifest().await.entries,
        root: content_root(),
        name: handle.get_name().await.to_string(),
        instance_version_id: handle.get_version().await.to_string(),
        dest: PathBuf::from(dest),
    };
    let path = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        transfer::write_legacy_zip(&input)
    })
    .await
    .map_err(|e| format!("La exportación falló: {e}"))??;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
#[path = "../../tests/commands/instance/transfer.rs"]
mod tests;
