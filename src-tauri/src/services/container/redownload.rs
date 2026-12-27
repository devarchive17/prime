//! Recuperación de referencias rotas: conserva la fuente original al importar
//! un recurso compartido y la usa para volver a descargarlo si el origen se borra.

use std::path::Path;
use std::time::Duration;

use super::model::{ContainerContentEntry, ContentKind};
use crate::commands::instance::mods::{PerFileCacheEntry, repo_path};
use crate::services::{
    AddonManager, InstanceHandle, ModSource, PackCacheEntry, PackFullCacheEntry, compute_file_sha1,
    file_fingerprint,
};
use tracing::warn;

fn cached_mod_entry(dir: &Path, file_name: &str, sha1: &str) -> Option<PerFileCacheEntry> {
    let repo = ablage::Repo::open(repo_path(dir));
    for key in [file_name.to_string(), sha1.to_string()] {
        let Some(entry) = repo.get(&key) else {
            continue;
        };
        let Ok(cached) = postcard::from_bytes::<PerFileCacheEntry>(&entry.data) else {
            continue;
        };
        if cached.sha1.is_empty() || cached.sha1.eq_ignore_ascii_case(sha1) {
            return Some(cached);
        }
    }
    None
}

fn cached_mod_source(dir: &Path, file_name: &str, sha1: &str) -> Option<ModSource> {
    cached_mod_entry(dir, file_name, sha1).map(|entry| entry.source)
}

fn cached_pack_source(dir: &Path, file_name: &str, sha1: &str) -> Option<ModSource> {
    let path = crate::services::pack_cache_path_custom(dir);
    if !path.exists() {
        return None;
    }
    let repo = ablage::Repo::open(&path);
    let entry = repo.get(file_name)?;
    if let Ok(full) = postcard::from_bytes::<PackFullCacheEntry>(&entry.data)
        && (full.sha1.is_empty() || full.sha1.eq_ignore_ascii_case(sha1))
    {
        return Some(full.source);
    }
    postcard::from_bytes::<PackCacheEntry>(&entry.data)
        .ok()
        .map(|entry| entry.source)
}

/// Guarda en el contenedor destino la fuente (Modrinth/CurseForge) del archivo
/// importado, para poder redescargarlo aunque el contenedor original desaparezca.
pub(super) async fn copy_source_cache(
    source: &InstanceHandle,
    target: &InstanceHandle,
    kind: ContentKind,
    file_name: &str,
    sha1: &str,
) {
    let source_game = source.get_game_dir().await;
    let target_game = target.get_game_dir().await;
    let source_instance = source.get_instance_dir().await;
    let target_instance = target.get_instance_dir().await;
    let source_version = source.get_version().await;
    let target_version = target.get_version().await;
    let file_name = file_name.to_string();
    let sha1 = sha1.to_string();
    let result = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let kind_dir = kind
            .dir_name()
            .ok_or_else(|| "Tipo de contenido no soportado".to_string())?;
        if kind == ContentKind::Mod {
            let source_dir = source_game.join("mods");
            let Some(cached) = cached_mod_entry(&source_dir, &file_name, &sha1) else {
                return Ok(());
            };
            if matches!(cached.source, ModSource::Local) {
                return Ok(());
            }
            let target_dir = target_game.join("mods");
            let target_path = target_dir.join(&file_name);
            let metadata = std::fs::metadata(&target_path).map_err(|e| e.to_string())?;
            let fingerprint = file_fingerprint(
                &file_name,
                &metadata.modified().map_err(|e| e.to_string())?,
                metadata.len(),
            );
            let entry = PerFileCacheEntry {
                sha1,
                metadata: cached
                    .metadata
                    .or_else(|| AddonManager::get_mod_metadata_only(&target_path)),
                redistribution_allowed: cached.redistribution_allowed,
                source: cached.source,
            };
            let data = postcard::to_stdvec(&entry).map_err(|e| e.to_string())?;
            let mut repo = ablage::Repo::open(repo_path(&target_dir));
            repo.put(
                file_name,
                ablage::Entry {
                    version: 1,
                    fingerprint,
                    data,
                },
            );
            repo.flush().map_err(|e| e.to_string())?;
            return Ok(());
        }
        let physical = crate::services::pack_dir::physical_pack_dir(&source_version, kind_dir);
        let source_dir = source_instance.join(physical);
        let Some(source) = cached_pack_source(&source_dir, &file_name, &sha1) else {
            return Ok(());
        };
        if matches!(source, ModSource::Local) {
            return Ok(());
        }
        let physical = crate::services::pack_dir::physical_pack_dir(&target_version, kind_dir);
        let target_dir = target_instance.join(physical);
        std::fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
        crate::services::save_pack_cache(&target_dir, &file_name, &PackCacheEntry { source });
        Ok(())
    })
    .await;
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            warn!(instance = %target.uuid, %error, "No se copió la fuente del recurso importado")
        }
        Err(error) => {
            warn!(instance = %target.uuid, %error, "Falló la copia de la fuente del recurso importado")
        }
    }
}

pub(super) async fn resolve_source(
    handle: &InstanceHandle,
    entry: &ContainerContentEntry,
) -> Result<Option<ModSource>, String> {
    let game_dir = handle.get_game_dir().await;
    let instance_dir = handle.get_instance_dir().await;
    let version = handle.get_version().await;
    let kind = entry.kind;
    let file_name = entry.file_name.clone();
    let sha1 = entry.id.clone();
    let cached = tokio::task::spawn_blocking(move || match kind {
        ContentKind::Mod => cached_mod_source(&game_dir.join("mods"), &file_name, &sha1),
        ContentKind::ResourcePack | ContentKind::ShaderPack => {
            let dir = kind.dir_name().map(|dir| {
                instance_dir.join(crate::services::pack_dir::physical_pack_dir(&version, dir))
            });
            dir.and_then(|dir| cached_pack_source(&dir, &file_name, &sha1))
        }
        _ => None,
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Some(source) = cached
        && !matches!(source, ModSource::Local)
    {
        return Ok(Some(source));
    }
    let hashes = [entry.id.clone()];
    let found = crate::commands::instance::mods::resolve_modrinth_hashes(&hashes)
        .await
        .unwrap_or_default();
    let found = found
        .get(&entry.id.to_ascii_lowercase())
        .or_else(|| found.get(&entry.id));
    Ok(found.map(|version| ModSource::Modrinth {
        project_id: version.project_id.clone(),
        version_id: version.id.clone(),
        slug: None,
    }))
}

struct RemoteDownload {
    url: String,
    sha1: String,
    size: u64,
}

async fn remote_download(source: &ModSource) -> Result<RemoteDownload, String> {
    match source {
        ModSource::Local => Err("Este recurso no se descargó de Modrinth ni CurseForge".into()),
        ModSource::Modrinth {
            project_id,
            version_id,
            ..
        } => {
            let client = reqwest::Client::builder()
                .user_agent(concat!("CubicLauncher/", env!("CARGO_PKG_VERSION")))
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(|e| e.to_string())?;
            let data: serde_json::Value = client
                .get(format!(
                    "https://api.modrinth.com/v2/version/{}",
                    urlencoding::encode(version_id)
                ))
                .send()
                .await
                .map_err(|e| e.to_string())?
                .error_for_status()
                .map_err(|e| e.to_string())?
                .json()
                .await
                .map_err(|e| e.to_string())?;
            if data["project_id"].as_str() != Some(project_id.as_str()) {
                return Err("La versión ya no pertenece al proyecto original".into());
            }
            let files = data["files"]
                .as_array()
                .ok_or("La versión no tiene archivos")?;
            let file = files
                .iter()
                .find(|file| file["primary"].as_bool() == Some(true))
                .or_else(|| files.first())
                .ok_or("La versión no tiene archivos")?;
            Ok(RemoteDownload {
                url: file["url"]
                    .as_str()
                    .ok_or("Falta el enlace de descarga")?
                    .to_string(),
                sha1: file["hashes"]["sha1"]
                    .as_str()
                    .ok_or("Falta el hash SHA-1")?
                    .to_string(),
                size: file["size"].as_u64().ok_or("Falta el tamaño del archivo")?,
            })
        }
        ModSource::CurseForge {
            project_id,
            file_id,
        } => {
            let file_id: u32 = file_id
                .parse()
                .map_err(|_| "ID de archivo CurseForge inválido")?;
            let files =
                crate::services::curseforge_api::CurseForgeClient::from_settings_or_default()
                    .get_mod_files(&[file_id])
                    .await
                    .map_err(|e| e.to_string())?;
            let file = files
                .first()
                .ok_or("El archivo de CurseForge no está disponible")?;
            if file.mod_id.map(|id| id.to_string()).as_deref() != Some(project_id.as_str()) {
                return Err("El archivo ya no pertenece al proyecto original".into());
            }
            let sha1 = file
                .hashes
                .iter()
                .find(|hash| hash.algo == 1)
                .map(|hash| hash.value.clone())
                .ok_or("El archivo no tiene hash SHA-1")?;
            let url = file.download_url.clone().unwrap_or_else(|| {
                crate::services::curseforge_api::curseforge_cdn_url(file.id, &file.file_name)
            });
            Ok(RemoteDownload {
                url,
                sha1,
                size: file.file_length,
            })
        }
    }
}

pub(super) async fn download_verified(
    source: &ModSource,
    expected_sha1: &str,
    dest: &Path,
) -> Result<(), String> {
    let remote = remote_download(source).await?;
    if remote.sha1.len() != 40
        || !remote.sha1.bytes().all(|b| b.is_ascii_hexdigit())
        || !remote.sha1.eq_ignore_ascii_case(expected_sha1)
    {
        return Err("La descarga ya no coincide con el archivo original".into());
    }
    let client = reqwest::Client::builder()
        .user_agent(concat!("CubicLauncher/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(&remote.url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "No se pudo descargar el archivo (HTTP {})",
            response.status()
        ));
    }
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| e.to_string())?;
    use tokio::io::AsyncWriteExt;
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    let dest = dest.to_path_buf();
    let expected = expected_sha1.to_string();
    let size = remote.size;
    tokio::task::spawn_blocking(move || {
        let actual = compute_file_sha1(&dest)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err("El archivo descargado no coincide con el original".into());
        }
        if size > 0 && std::fs::metadata(&dest).map_err(|e| e.to_string())?.len() != size {
            return Err("El tamaño del archivo descargado no coincide con el original".into());
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
