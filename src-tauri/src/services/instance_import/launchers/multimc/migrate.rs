//! Migración de datos de juego desde instancias MultiMC / Prism Launcher.

use super::ImportError;
use std::path::{Path, PathBuf};

/// Datos de Minecraft que migraremos desde el directorio de juego.
pub(crate) const FOLDERS_TO_MIGRATE: &[&str] = &[
    "mods",
    "resourcepacks",
    "shaderpacks",
    "saves",
    "screenshots",
    "data",
    "config",
    "scripts",
    "defaultconfigs",
    "kubejs",
    "options.txt",
    "optionsof.txt",
    "servers.dat",
    "texturepacks",
    "optionsshaders.txt",
    "journeymap",
    "XaeroWaypoints",
    "XaeroWorldMap",
];

/// Devuelve el directorio de juego real dentro de la instancia extraída.
pub fn resolve_game_dir(instance_path: &Path) -> PathBuf {
    let dot_minecraft = instance_path.join(".minecraft");
    if dot_minecraft.exists() {
        dot_minecraft
    } else {
        instance_path.join("minecraft")
    }
}

/// Migra carpetas y archivos relevantes del directorio de juego fuente al destino.
///
/// Solo mueve lo que está dentro de `staging_root`, la extracción temporal del
/// launcher; cualquier otro origen se copia y queda intacto.
pub async fn migrate_game_data(
    source: &Path,
    target: &Path,
    staging_root: Option<&Path>,
) -> Result<(), ImportError> {
    for relative in FOLDERS_TO_MIGRATE {
        let src = source.join(relative);
        if !src.exists() {
            continue;
        }
        let dst = target.join(relative);

        // Si mover falla (otro disco, destino ocupado) se copia.
        if staging_root.is_some_and(|root| is_inside(&src, root))
            && tokio::fs::rename(&src, &dst).await.is_ok()
        {
            inherit_dir_permissions(&dst, target);
            continue;
        }

        if src.is_dir() {
            copy_dir_recursively(&src, &dst).await?;
        } else if let Some(parent) = dst.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(ImportError::Io)?;
            tokio::fs::copy(&src, &dst)
                .await
                .map_err(|e| ImportError::ProviderError {
                    provider: "MultiMC".into(),
                    message: format!("Error copiando {:?} a {:?}: {e}", src, dst),
                })?;
        }
    }
    Ok(())
}

async fn copy_dir_recursively(src: &Path, dst: &Path) -> Result<(), ImportError> {
    tokio::fs::create_dir_all(dst)
        .await
        .map_err(|e| ImportError::ProviderError {
            provider: "MultiMC".into(),
            message: format!("Error creando directorio {:?}: {e}", dst),
        })?;

    let mut entries = tokio::fs::read_dir(src)
        .await
        .map_err(|e| ImportError::ProviderError {
            provider: "MultiMC".into(),
            message: format!("Error leyendo directorio {:?}: {e}", src),
        })?;

    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        let dest = dst.join(entry.file_name());

        if path.is_dir() {
            Box::pin(copy_dir_recursively(&path, &dest)).await?;
        } else {
            tokio::fs::copy(&path, &dest)
                .await
                .map_err(|e| ImportError::ProviderError {
                    provider: "MultiMC".into(),
                    message: format!("Error copiando {:?} a {:?}: {e}", path, dest),
                })?;
        }
    }

    Ok(())
}

fn is_inside(path: &Path, root: &Path) -> bool {
    match (path.canonicalize(), root.canonicalize()) {
        (Ok(path), Ok(root)) => path != root && path.starts_with(root),
        _ => false,
    }
}

/// La extracción crea carpetas privadas (0700); al moverlas deben quedar con los
/// mismos permisos que el resto del contenedor, igual que al copiarlas.
fn inherit_dir_permissions(path: &Path, model: &Path) {
    #[cfg(unix)]
    {
        fn apply(dir: &Path, permissions: &std::fs::Permissions) {
            if !std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()) {
                return;
            }
            let _ = std::fs::set_permissions(dir, permissions.clone());
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                apply(&entry.path(), permissions);
            }
        }
        if let Ok(meta) = std::fs::metadata(model) {
            apply(path, &meta.permissions());
        }
    }
    #[cfg(not(unix))]
    let _ = (path, model);
}

/// Resuelve la ruta del icono de la instancia si existe.
pub fn resolve_icon_path(instance_path: &Path, icon_key: &Option<String>) -> Option<PathBuf> {
    let game_icon = resolve_game_dir(instance_path).join("icon.png");
    if game_icon.is_file() {
        return Some(game_icon);
    }

    if let Some(key) = icon_key
        && key != "default"
        && key != "logo"
    {
        let custom = instance_path.join(format!("{}.png", key));
        if custom.is_file() {
            return Some(custom);
        }
    }

    None
}
