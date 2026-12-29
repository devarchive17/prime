//! Provider para ZIPs exportados por Papi Launcher Legacy (ZIP Papi Launcher Legacy).
//!
//! El ZIP trae `pack_info.json` (`name`, `version`, `mcVersion`, `loader`),
//! `content.json` y las carpetas del juego en la raíz. `mcVersion` suele ser
//! un texto tipo «Forge 1.20.1» sin la build del loader, así que la versión de
//! instancia se resuelve buscando una instalada compatible o la última
//! estable del catálogo, y como último recurso Vanilla.

use super::super::{
    ImportError, InstanceImportPlan, InstanceImporter, discard_on_error, extractor, finish_import,
};
use super::multimc::migrate::migrate_game_data;
use crate::core::PathManager;
use crate::services::container::transfer::{
    adopt_flat_content_with_disabled_and_storage, parse_loader_word, parse_mc_version,
    read_legacy_disabled, resolve_payload_root,
};
use crate::services::container::{ContainerManifest, ContentStorage, content_root};
use crate::services::{InstanceDto, InstanceHandle, InstanceManager};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use tracing::{info, warn};

/// Provider para ZIPs de Papi Launcher Legacy.
pub struct LegacyProvider;

#[derive(Debug, Clone)]
struct PackInfo {
    name: String,
    mc_version_raw: String,
    loader_raw: String,
}

impl PackInfo {
    fn mc_version(&self) -> Option<String> {
        parse_mc_version(&self.mc_version_raw)
    }

    /// Nombre del loader en minúsculas, si el pack declara uno soportado.
    fn loader_word(&self) -> Option<String> {
        let word = self.loader_raw.trim().to_ascii_lowercase();
        let word = if word.is_empty() || word == "unknown" {
            parse_loader_word(&self.mc_version_raw)?
        } else {
            word
        };
        if word == "vanilla" { None } else { Some(word) }
    }
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => word.to_string(),
    }
}

/// Icono preset del loader, igual que al crear a mano: el ZIP Legacy no trae icono.
fn loader_icon(version_id: &str) -> Option<String> {
    let game = zellkern::GameVersion::from_version_id(version_id);
    let file = match game.loader.name() {
        "Forge" => "forge.png",
        "NeoForge" => "neoforged.png",
        "Fabric" => "fabric.png",
        "Quilt" => "quilt.png",
        "OptiFine" => "optifine.png",
        _ => return None,
    };
    Some(format!("/images/instances/{file}"))
}

/// El `mcVersion` ya es un id completo (`1.20.1-forge-47.2.0`) y se puede usar tal cual.
fn full_version_id(raw: &str) -> Option<String> {
    let game = zellkern::GameVersion::from_version_id(raw);
    if game.loader.is_vanilla() {
        return None;
    }
    game.to_version_id()
        .eq_ignore_ascii_case(raw)
        .then(|| raw.to_string())
}

fn parse_pack_info(root: &Path) -> Result<PackInfo, ImportError> {
    let path = root.join("pack_info.json");
    let text = std::fs::read_to_string(&path).map_err(|e| ImportError::ProviderError {
        provider: "Papi Launcher Legacy".into(),
        message: format!("No se pudo leer pack_info.json: {e}"),
    })?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| ImportError::ProviderError {
            provider: "Papi Launcher Legacy".into(),
            message: format!("pack_info.json inválido: {e}"),
        })?;
    let get = |k: &str| {
        value
            .get(k)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let name = get("name");
    Ok(PackInfo {
        name: if name.trim().is_empty() {
            "Imported".to_string()
        } else {
            name
        },
        mc_version_raw: get("mcVersion"),
        loader_raw: get("loader"),
    })
}

fn payload_root(preview_dir: &Path) -> std::path::PathBuf {
    resolve_payload_root(preview_dir)
}

impl InstanceImporter for LegacyProvider {
    fn id(&self) -> &'static str {
        "legacy"
    }

    fn display_name(&self) -> &'static str {
        "Papi Launcher Legacy"
    }

    fn detect(&self, preview_dir: &Path) -> bool {
        payload_root(preview_dir).join("pack_info.json").is_file()
    }

    fn preview(&self, preview_dir: &Path) -> Result<InstanceImportPlan, ImportError> {
        let root = payload_root(preview_dir);
        let info = parse_pack_info(&root)?;
        let loader_word = info.loader_word();
        let mut warnings = Vec::new();
        if info.mc_version().is_none() {
            warnings
                .push("No se pudo determinar la versión de Minecraft desde pack_info.json.".into());
        } else if loader_word.is_some() && full_version_id(&info.mc_version_raw).is_none() {
            warnings.push(
                "El ZIP no indica la build del loader; se buscará una versión instalada compatible o la última estable."
                    .into(),
            );
        }
        if let Some(word) = &loader_word
            && !matches!(
                word.as_str(),
                "forge" | "neoforge" | "fabric" | "quilt" | "optifine"
            )
        {
            warnings.push(format!(
                "Loader no soportado ({word}). Se importará como Vanilla + archivos."
            ));
        }

        Ok(InstanceImportPlan {
            format_id: self.id(),
            format_name: self.display_name(),
            original_name: info.name.clone(),
            sanitized_name: crate::services::instance_import::sanitize_instance_name(&info.name),
            minecraft_version: info.mc_version(),
            loader: loader_word.as_deref().map(capitalize),
            loader_version: None,
            warnings,
            preview_token: String::new(),
        })
    }

    fn import<'a>(
        &'a self,
        preview_dir: &'a Path,
        target_name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<InstanceDto, ImportError>> + Send + 'a>> {
        Box::pin(import_legacy_instance(preview_dir, target_name))
    }
}

fn pick_catalog<'a>(
    entries: impl Iterator<Item = (&'a str, &'a str, bool)>,
    mc: &str,
) -> Option<String> {
    let mut first: Option<String> = None;
    for (version_id, game_version, stable) in entries {
        if game_version != mc {
            continue;
        }
        if stable {
            return Some(version_id.to_string());
        }
        if first.is_none() {
            first = Some(version_id.to_string());
        }
    }
    first
}

/// Resuelve el `version_id` de la instancia: id completo declarado, versión
/// instalada compatible, última estable del catálogo o Vanilla.
async fn resolve_version_id(info: &PackInfo) -> Option<String> {
    if let Some(full) = full_version_id(&info.mc_version_raw) {
        return Some(full);
    }
    let mc = info.mc_version()?;
    let Some(loader) = info.loader_word() else {
        return Some(mc);
    };

    let shared = PathManager::get().get_shared_dir();
    for installed in crate::services::version_installation::installed_versions(&shared) {
        let game = zellkern::GameVersion::from_version_id(&installed);
        if game.mc_version == mc && game.loader.name().eq_ignore_ascii_case(&loader) {
            return Some(installed);
        }
    }

    match loader.as_str() {
        "forge" => {
            if let Ok(versions) = crate::commands::download::get_forge_versions().await
                && let Some(id) = pick_catalog(
                    versions
                        .iter()
                        .map(|v| (v.version_id.as_str(), v.game_version.as_str(), v.stable)),
                    &mc,
                )
            {
                return Some(id);
            }
        }
        "neoforge" => {
            if let Ok(versions) = crate::commands::download::get_neoforge_versions().await
                && let Some(id) = pick_catalog(
                    versions
                        .iter()
                        .map(|v| (v.version_id.as_str(), v.game_version.as_str(), v.stable)),
                    &mc,
                )
            {
                return Some(id);
            }
        }
        "fabric" | "quilt" => {
            let fetched = if loader == "fabric" {
                crate::commands::download::get_fabric_loader_versions(mc.clone()).await
            } else {
                crate::commands::download::get_quilt_loader_versions(mc.clone()).await
            };
            if let Ok(versions) = fetched {
                let chosen = versions
                    .iter()
                    .find(|v| v.stable)
                    .or_else(|| versions.first());
                if let Some(entry) = chosen {
                    let raw_loader = if loader == "fabric" {
                        zellkern::Loader::Fabric(entry.version.clone())
                    } else {
                        zellkern::Loader::Quilt(entry.version.clone())
                    };
                    return Some(
                        zellkern::GameVersion {
                            mc_version: mc.clone(),
                            loader: raw_loader,
                        }
                        .to_version_id(),
                    );
                }
            }
        }
        "optifine" => {
            if let Ok(catalog) =
                crate::commands::download::get_loader_version_catalog("optifine".into(), None).await
            {
                for group in &catalog.games {
                    if group.game_version == mc {
                        let chosen = group
                            .versions
                            .iter()
                            .find(|v| v.stable)
                            .or_else(|| group.versions.first());
                        if let Some(entry) = chosen {
                            return Some(entry.version_id.clone());
                        }
                    }
                }
            }
        }
        _ => {}
    }

    warn!("No se pudo resolver la build de {loader} para Minecraft {mc}; se importa como Vanilla");
    Some(mc)
}

async fn import_legacy_instance(
    preview_dir: &Path,
    target_name: &str,
) -> Result<InstanceDto, ImportError> {
    let (handle, version_id) = create_legacy_instance(
        InstanceManager::get(),
        &extractor::staging_root(),
        preview_dir,
        target_name,
    )
    .await?;
    let dto = finish_import(&handle, version_id).await;
    info!("Contenedor Legacy importado: uuid={}", handle.uuid);
    Ok(dto)
}

/// Crea el contenedor y lo llena. Si algo falla no queda contenedor.
pub(in crate::services::instance_import) async fn create_legacy_instance(
    manager: &InstanceManager,
    staging_root: &Path,
    preview_dir: &Path,
    target_name: &str,
) -> Result<(InstanceHandle, String), ImportError> {
    let root = payload_root(preview_dir);
    let info = parse_pack_info(&root)?;
    let final_name = if target_name.trim().is_empty() {
        crate::services::instance_import::sanitize_instance_name(&info.name)
    } else {
        target_name.to_string()
    };

    let Some(version_id) = resolve_version_id(&info).await else {
        return Err(ImportError::UnknownMinecraftVersion);
    };

    info!(
        "Importando contenedor Papi Launcher Legacy desde {:?} como '{}' ({version_id})",
        preview_dir, final_name
    );

    let handle = manager
        .create_instance(
            final_name,
            version_id.clone(),
            loader_icon(&version_id),
            ContentStorage::Exclusive,
        )
        .await
        .map_err(|e| match e {
            crate::core::errors::instance::InstanceError::AlreadyExists => {
                ImportError::ProviderError {
                    provider: "Papi Launcher Legacy".into(),
                    message: "Ya existe una instancia con ese nombre".into(),
                }
            }
            other => ImportError::Instance(other),
        })?;

    let filled = fill_legacy_instance(&handle, staging_root, &root, &version_id).await;
    discard_on_error(manager, &handle, filled).await?;
    Ok((handle, version_id))
}

async fn fill_legacy_instance(
    handle: &InstanceHandle,
    staging_root: &Path,
    root: &Path,
    version_id: &str,
) -> Result<(), ImportError> {
    let files_guard = handle
        .try_lock_files()
        .map_err(|message| ImportError::ProviderError {
            provider: "Papi Launcher Legacy".into(),
            message,
        })?;
    let instance_dir = handle.get_instance_dir().await;

    if root.exists() {
        migrate_game_data(root, &instance_dir, Some(staging_root)).await?;
    }

    // Adopta mods/resourcepacks/shaderpacks al almacén y respeta los
    // deshabilitados que marca content.json.
    let disabled = read_legacy_disabled(root);
    let adopt_dir = instance_dir.clone();
    let adopt_version = version_id.to_string();
    let (entries, warnings) = tokio::task::spawn_blocking(move || {
        adopt_flat_content_with_disabled_and_storage(
            &adopt_dir,
            &adopt_version,
            &content_root(),
            &disabled,
            crate::services::container::ContentStorage::Exclusive,
        )
    })
    .await
    .map_err(|e| ImportError::ProviderError {
        provider: "Papi Launcher Legacy".into(),
        message: format!("La adopción de contenido falló: {e}"),
    })?;
    for warning in &warnings {
        warn!("Importación Legacy: {warning}");
    }
    if !entries.is_empty() {
        handle
            .set_content_manifest(ContainerManifest {
                schema_version: ContainerManifest::default().schema_version,
                content_storage: crate::services::container::ContentStorage::Exclusive,
                shared_with_others: false,
                entries,
            })
            .await;
    }

    files_guard
        .save_if_dirty()
        .await
        .map_err(|e| ImportError::ProviderError {
            provider: "Papi Launcher Legacy".into(),
            message: format!("Error guardando la instancia importada: {e}"),
        })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_id_completo() {
        assert_eq!(
            full_version_id("1.20.1-forge-47.2.0").as_deref(),
            Some("1.20.1-forge-47.2.0")
        );
        assert_eq!(full_version_id("Forge 1.20.1"), None);
        assert_eq!(full_version_id("1.20.1-Forge"), None);
        assert_eq!(full_version_id("1.20.1"), None);
    }

    #[test]
    fn icono_segun_loader() {
        assert_eq!(
            loader_icon("1.20.1-forge-47.2.0").as_deref(),
            Some("/images/instances/forge.png")
        );
        assert_eq!(
            loader_icon("1.21-neoforge-21.0.0").as_deref(),
            Some("/images/instances/neoforged.png")
        );
        assert_eq!(
            loader_icon("fabric-loader-0.15.11-1.20.1").as_deref(),
            Some("/images/instances/fabric.png")
        );
        assert_eq!(loader_icon("1.20.1"), None);
    }
}
