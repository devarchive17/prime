//! Provider para instancias exportadas por MultiMC, Prism Launcher y forks compatibles.

use super::super::InstanceImporter;
use super::super::{ImportError, InstanceImportPlan, discard_on_error, extractor, finish_import};
use crate::services::container::ContentStorage;
use crate::services::instance_manager::data::RamOverrides;
use crate::services::{InstOverrides, InstanceDto, InstanceHandle, InstanceManager};
use migrate::{migrate_game_data, resolve_game_dir, resolve_icon_path};
use parser::parse_multimc_instance;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use tracing::{info, warn};

pub mod migrate;
pub(crate) mod parser;

/// Provider para ZIPs de MultiMC / Prism Launcher.
pub struct MultimcProvider;

impl InstanceImporter for MultimcProvider {
    fn id(&self) -> &'static str {
        "multimc"
    }

    fn display_name(&self) -> &'static str {
        "MultiMC (Forks)"
    }

    fn detect(&self, preview_dir: &Path) -> bool {
        preview_dir.join("instance.cfg").is_file()
    }

    fn preview(&self, preview_dir: &Path) -> Result<InstanceImportPlan, ImportError> {
        let meta = parse_multimc_instance(preview_dir)?;

        Ok(InstanceImportPlan {
            format_id: self.id(),
            format_name: self.display_name(),
            original_name: meta.original_name.clone(),
            sanitized_name: meta.sanitized_name.clone(),
            minecraft_version: meta.game_version.as_ref().map(|gv| gv.mc_version.clone()),
            loader: meta
                .game_version
                .as_ref()
                .map(|gv| gv.loader.name().to_string()),
            loader_version: meta
                .game_version
                .as_ref()
                .and_then(|gv| gv.loader.version().map(|s| s.to_string())),
            warnings: build_warnings(&meta),
            preview_token: String::new(),
        })
    }

    fn import<'a>(
        &'a self,
        preview_dir: &'a Path,
        target_name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<InstanceDto, ImportError>> + Send + 'a>> {
        Box::pin(import_multimc_instance(preview_dir, target_name))
    }
}

fn build_warnings(meta: &parser::MultiMcInstanceMeta) -> Vec<String> {
    let mut warnings = Vec::new();
    if !meta.unsupported_loaders.is_empty() {
        warnings.push(format!(
            "Loaders no soportados detectados: {}. Se importará como Vanilla + archivos.",
            meta.unsupported_loaders.join(", ")
        ));
    }
    warnings
}

async fn import_multimc_instance(
    preview_dir: &Path,
    target_name: &str,
) -> Result<InstanceDto, ImportError> {
    let (handle, version_id) = create_multimc_instance(
        InstanceManager::get(),
        &extractor::staging_root(),
        preview_dir,
        target_name,
    )
    .await?;
    let dto = finish_import(&handle, version_id).await;
    info!("Instancia importada exitosamente: uuid={}", handle.uuid);
    Ok(dto)
}

/// Crea el contenedor y lo llena. Si algo falla no queda contenedor.
async fn create_multimc_instance(
    manager: &InstanceManager,
    staging_root: &Path,
    preview_dir: &Path,
    target_name: &str,
) -> Result<(InstanceHandle, String), ImportError> {
    let meta = parse_multimc_instance(preview_dir)?;
    let final_name = if target_name.trim().is_empty() {
        meta.sanitized_name.clone()
    } else {
        target_name.to_string()
    };

    info!(
        "Importando instancia MultiMC/Prism desde {:?} como '{}'",
        preview_dir, final_name
    );

    let version_id = meta
        .version_id()
        .ok_or(ImportError::UnknownMinecraftVersion)?;

    let handle = manager
        .create_instance(
            final_name,
            version_id.clone(),
            None,
            ContentStorage::Exclusive,
        )
        .await
        .map_err(|e| match e {
            crate::core::errors::instance::InstanceError::AlreadyExists => {
                ImportError::ProviderError {
                    provider: "MultiMC".into(),
                    message: "Ya existe una instancia con ese nombre".into(),
                }
            }
            other => ImportError::Instance(other),
        })?;

    let filled = fill_multimc_instance(&handle, staging_root, preview_dir, &meta).await;
    discard_on_error(manager, &handle, filled).await?;
    Ok((handle, version_id))
}

async fn fill_multimc_instance(
    handle: &InstanceHandle,
    staging_root: &Path,
    preview_dir: &Path,
    meta: &parser::MultiMcInstanceMeta,
) -> Result<(), ImportError> {
    let files_guard = handle
        .try_lock_files()
        .map_err(|message| ImportError::ProviderError {
            provider: "MultiMC".into(),
            message,
        })?;
    let instance_dir = handle.get_instance_dir().await;
    let source_game_dir = resolve_game_dir(preview_dir);

    if source_game_dir.exists() {
        migrate_game_data(&source_game_dir, &instance_dir, Some(staging_root)).await?;
    }

    if let Some(icon_path) = resolve_icon_path(preview_dir, &meta.icon_key) {
        let dest_icon = instance_dir.join("icon.png");
        if let Err(e) = tokio::fs::copy(&icon_path, &dest_icon).await {
            warn!("No se pudo copiar el icono {:?}: {}", icon_path, e);
        } else {
            handle
                .set_icon(Some(dest_icon.to_string_lossy().to_string()))
                .await;
        }
    }

    let has_memory = meta.min_memory.is_some() || meta.max_memory.is_some();
    let jvm_args = (!meta.jvm_args.is_empty()).then(|| meta.jvm_args.clone());
    if has_memory || jvm_args.is_some() {
        let overrides = InstOverrides {
            java_version: None,
            memory: has_memory.then(|| RamOverrides {
                min_mem: meta.min_memory.unwrap_or(512),
                max_mem: meta.max_memory.unwrap_or(2048),
            }),
            jvm_args,
        };
        handle.set_overrides(Some(overrides)).await;
    }

    files_guard
        .save_if_dirty()
        .await
        .map_err(|e| ImportError::ProviderError {
            provider: "MultiMC".into(),
            message: format!("Error guardando la instancia importada: {e}"),
        })?;

    Ok(())
}
