use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

use crate::core::path_manager::PathManager;
use crate::services::{compute_file_sha1, compute_file_sha1_cached, pack_dir};
use zellkern::path_security::{is_link_metadata, retry_on_blocked};

use super::model::{
    ContainerContentEntry, ContainerManifest, ContentKind, ContentStorage, LinkKind,
};

/// Cómo se crea el archivo de contenido en el gameDir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LinkMode {
    Native,
    /// Fuerza la copia atómica; las pruebas simulan un volumen sin enlaces.
    #[cfg(test)]
    Copy,
}

/// Crea la entrada del blob inmutable en el gameDir. Unix: symlink → hardlink
/// → copia atómica. Windows: hardlink → copia atómica; nunca symlinks, que
/// exigen administrador o Modo desarrollador.
pub(super) fn link_or_copy(blob: &Path, target: &Path) -> Result<LinkKind, String> {
    link_or_copy_with(blob, target, platform_link)
}

fn platform_link(blob: &Path, target: &Path) -> Option<LinkKind> {
    #[cfg(unix)]
    match retry_on_blocked(|| std::os::unix::fs::symlink(blob, target)) {
        Ok(()) => {
            info!("deploy: symlink {:?} -> {:?}", target, blob);
            return Some(LinkKind::Symlink);
        }
        Err(e) => info!(
            "deploy: symlink no disponible para {:?}: {e}; se intenta hardlink",
            target
        ),
    }
    match retry_on_blocked(|| fs::hard_link(blob, target)) {
        Ok(()) => {
            info!("deploy: hardlink {:?} -> {:?}", target, blob);
            Some(LinkKind::Hardlink)
        }
        Err(e) => {
            info!(
                "deploy: hardlink falló para {:?}: {e}; se usa copia",
                target
            );
            None
        }
    }
}

pub(super) fn link_or_copy_with(
    blob: &Path,
    target: &Path,
    link: impl FnOnce(&Path, &Path) -> Option<LinkKind>,
) -> Result<LinkKind, String> {
    if let Some(parent) = target.parent() {
        retry_on_blocked(|| fs::create_dir_all(parent))
            .map_err(|e| format!("No se pudo crear {:?}: {e}", parent))?;
    }
    if let Some(kind) = link(blob, target) {
        return Ok(kind);
    }
    info!("deploy: copia atómica {:?} -> {:?}", target, blob);
    copy_atomic(blob, target)?;
    Ok(LinkKind::Copy)
}

fn persist_noclobber_retry(temp: tempfile::NamedTempFile, target: &Path) -> Result<(), String> {
    let mut temp = Some(temp);
    retry_on_blocked(|| {
        let file = temp.take().expect("temporary file restored on retry");
        match file.persist_noclobber(target) {
            Ok(_) => Ok(()),
            Err(e) => {
                let error = e.error;
                temp = Some(e.file);
                Err(error)
            }
        }
    })
    .map_err(|e| format!("No se pudo publicar {:?}: {e}", target))
}

pub(super) fn copy_atomic(blob: &Path, target: &Path) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("Ruta sin carpeta padre: {:?}", target))?;
    let mut temp = retry_on_blocked(|| tempfile::NamedTempFile::new_in(parent))
        .map_err(|e| format!("No se pudo crear un temporal en {:?}: {e}", parent))?;
    io::copy(
        &mut fs::File::open(blob).map_err(|e| e.to_string())?,
        &mut temp,
    )
    .map_err(|e| format!("No se pudo copiar {:?}: {e}", blob))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| format!("No se pudo sincronizar la copia: {e}"))?;
    persist_noclobber_retry(temp, target)
}

fn stage_copy(source: &Path, target: &Path) -> Result<tempfile::TempPath, String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("Ruta sin carpeta padre: {:?}", target))?;
    let mut temp = retry_on_blocked(|| tempfile::NamedTempFile::new_in(parent))
        .map_err(|e| format!("No se pudo crear un temporal en {:?}: {e}", parent))?;
    io::copy(
        &mut fs::File::open(source).map_err(|e| format!("No se pudo abrir {:?}: {e}", source))?,
        &mut temp,
    )
    .map_err(|e| format!("No se pudo copiar {:?}: {e}", source))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| format!("No se pudo sincronizar la copia: {e}"))?;
    Ok(temp.into_temp_path())
}

fn stage_blob_link(blob: &Path, target: &Path) -> Result<(tempfile::TempPath, LinkKind), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("Ruta sin carpeta padre: {:?}", target))?;
    let placeholder = retry_on_blocked(|| tempfile::NamedTempFile::new_in(parent))
        .map_err(|e| format!("No se pudo crear un temporal en {:?}: {e}", parent))?;
    let temp_path = placeholder.into_temp_path();
    retry_on_blocked(|| fs::remove_file(&temp_path))
        .map_err(|e| format!("No se pudo preparar {:?}: {e}", temp_path))?;
    if retry_on_blocked(|| fs::hard_link(blob, &temp_path)).is_ok() {
        return Ok((temp_path, LinkKind::Hardlink));
    }
    let mut copy = retry_on_blocked(|| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
    })
    .map_err(|e| format!("No se pudo crear la copia temporal: {e}"))?;
    io::copy(
        &mut fs::File::open(blob).map_err(|e| format!("No se pudo abrir {:?}: {e}", blob))?,
        &mut copy,
    )
    .map_err(|e| format!("No se pudo copiar {:?}: {e}", blob))?;
    copy.sync_all()
        .map_err(|e| format!("No se pudo sincronizar la copia: {e}"))?;
    Ok((temp_path, LinkKind::Copy))
}

pub(super) struct StorageConversion {
    backups: Vec<(PathBuf, tempfile::NamedTempFile)>,
    #[allow(dead_code)]
    affected_entries: Vec<usize>,
}

impl StorageConversion {
    #[allow(dead_code)]
    pub(super) fn affected_entries(&self) -> &[usize] {
        &self.affected_entries
    }

    pub(super) fn rollback(self) -> Result<(), String> {
        let mut errors = Vec::new();
        for (target, backup) in self.backups.into_iter().rev() {
            if let Err(error) = backup.persist(&target) {
                errors.push(format!("{:?}: {}", target, error.error));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

pub fn content_root() -> PathBuf {
    PathManager::get().get_shared_dir().join("content")
}

/// `true` si el blob del store no existe (enlace roto o contenido sin desplegar).
pub fn is_broken(root: &Path, entry: &ContainerContentEntry) -> bool {
    match blob_path(root, entry.kind, &entry.id, &entry.file_name) {
        Ok(blob) => {
            if entry.kind == ContentKind::World {
                !blob.is_dir()
            } else {
                !blob.is_file()
            }
        }
        Err(_) => true,
    }
}

/// Papelera interna por contenedor: ahí vive la copia de un mundo desactivado,
/// fuera de `saves/` para que Minecraft no lo liste. Nunca se copia: se mueve.
pub fn world_stash_path(game_dir: &Path, file_name: &str) -> Result<PathBuf, String> {
    Ok(game_dir.join(".papi-off").join("worlds").join(file_name))
}

fn world_local_copy(game_dir: &Path, version: &str, entry: &ContainerContentEntry) -> bool {
    let live = link_path(game_dir, version, ContentKind::World, &entry.file_name)
        .map(|p| is_real_dir(&p))
        .unwrap_or(false);
    let stashed = world_stash_path(game_dir, &entry.file_name)
        .map(|p| is_real_dir(&p))
        .unwrap_or(false);
    live || stashed
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.is_dir() && !is_link_metadata(&m))
        .unwrap_or(false)
}

/// Como `is_broken`, pero para entradas legacy mira el archivo del gameDir.
pub fn entry_broken(
    root: &Path,
    game_dir: &Path,
    version: &str,
    storage: ContentStorage,
    entry: &ContainerContentEntry,
) -> bool {
    if entry.link_kind == Some(LinkKind::Legacy) {
        return match legacy_target(game_dir, version, entry) {
            Ok(target) => !is_regular(&target),
            Err(_) => true,
        };
    }
    // Un mundo con copia local (activa o desactivada) sigue siendo jugable
    // aunque falte la base del store; solo está roto si no queda ninguna.
    if entry.kind == ContentKind::World {
        return !world_local_copy(game_dir, version, entry) && is_broken(root, entry);
    }
    if storage == ContentStorage::Exclusive {
        return legacy_target(game_dir, version, entry)
            .map(|target| !is_regular(&target))
            .unwrap_or(true);
    }
    is_broken(root, entry)
}

fn is_regular(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.is_file() && !is_link_metadata(&m))
        .unwrap_or(false)
}

/// Ruta real de una entrada legacy: el nombre tal cual o con `.disabled`
/// (lo deja el toggle de Cubic para mods).
fn legacy_target(
    game_dir: &Path,
    version: &str,
    entry: &ContainerContentEntry,
) -> Result<PathBuf, String> {
    let plain = link_path(game_dir, version, entry.kind, &entry.file_name)?;
    let disabled = link_path(
        game_dir,
        version,
        entry.kind,
        &format!("{}.disabled", entry.file_name),
    )?;
    if plain.exists() || !disabled.exists() {
        Ok(plain)
    } else {
        Ok(disabled)
    }
}

fn kind_dir(kind: ContentKind) -> Result<&'static str, String> {
    kind.dir_name()
        .ok_or_else(|| "Tipo de contenido desconocido".to_string())
}

pub(super) fn blob_path(
    root: &Path,
    kind: ContentKind,
    id: &str,
    file_name: &str,
) -> Result<PathBuf, String> {
    // El blob de un mundo es una carpeta `<id>` sin extensión: el nombre de
    // carpeta del mundo (con puntos y todo) no forma parte de su identidad.
    // Ojo: en el store vive en `world/`, no en `saves/` como en el gameDir.
    if kind == ContentKind::World {
        return Ok(root.join("world").join(id));
    }
    let extension = Path::new(file_name).extension().and_then(|e| e.to_str());
    let name = match extension {
        Some(ext) => format!("{id}.{ext}"),
        None => id.to_string(),
    };
    Ok(root.join(kind_dir(kind)?).join(name))
}

pub(super) fn link_path(
    game_dir: &Path,
    version: &str,
    kind: ContentKind,
    file_name: &str,
) -> Result<PathBuf, String> {
    let dir = pack_dir::physical_pack_dir(version, kind_dir(kind)?);
    Ok(game_dir.join(dir).join(file_name))
}

/// Archivo real de una entrada en su gameDir, esté habilitada o no.
pub(crate) fn entry_file_path(
    game_dir: &Path,
    version: &str,
    entry: &ContainerContentEntry,
) -> Option<PathBuf> {
    let names = if entry.enabled {
        [
            entry.file_name.clone(),
            format!("{}.disabled", entry.file_name),
        ]
    } else {
        [
            format!("{}.disabled", entry.file_name),
            entry.file_name.clone(),
        ]
    };
    names.into_iter().find_map(|name| {
        let path = link_path(game_dir, version, entry.kind, &name).ok()?;
        fs::metadata(&path)
            .ok()
            .filter(|meta| meta.is_file())
            .map(|_| path)
    })
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// El blob se guarda como `<sha1><ext>`; el nombre original va en un sidecar
/// para poder mostrarlo y reutilizarlo al enlazar.
fn write_name_sidecar(blob: &Path, file_name: &str) {
    let sidecar = format!("{}.name", blob.display());
    if !Path::new(&sidecar).exists() {
        let _ = fs::write(sidecar, file_name);
    }
}

fn publish_blob(
    root: &Path,
    source: &Path,
    entry: &ContainerContentEntry,
) -> Result<PathBuf, String> {
    let dest = blob_path(root, entry.kind, &entry.id, &entry.file_name)?;
    match fs::symlink_metadata(&dest) {
        Ok(meta) if meta.is_file() => {
            let actual = compute_file_sha1(&dest)?;
            if actual != entry.id {
                return Err(format!(
                    "El blob existente no coincide con su sha1; no se sobrescribe: {:?}",
                    dest
                ));
            }
            // El blob ya estaba en el store: no se toca ni el archivo ni su
            // sidecar. Convertir solo puede añadir blobs nuevos.
            return Ok(dest);
        }
        Ok(_) => {
            return Err(format!(
                "El blob existente no es un archivo regular: {:?}",
                dest
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("No se pudo leer {:?}: {e}", dest)),
    }

    let parent = dest
        .parent()
        .ok_or_else(|| format!("Ruta sin carpeta padre: {:?}", dest))?;
    retry_on_blocked(|| fs::create_dir_all(parent))
        .map_err(|e| format!("No se pudo crear {:?}: {e}", parent))?;
    let mut temp = retry_on_blocked(|| tempfile::NamedTempFile::new_in(parent))
        .map_err(|e| format!("No se pudo crear un temporal en {:?}: {e}", parent))?;
    io::copy(
        &mut fs::File::open(source).map_err(|e| format!("No se pudo abrir {:?}: {e}", source))?,
        &mut temp,
    )
    .map_err(|e| format!("No se pudo copiar {:?}: {e}", source))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| format!("No se pudo sincronizar el blob: {e}"))?;
    let actual = compute_file_sha1(temp.path())?;
    if actual != entry.id {
        return Err("El archivo cambió mientras se copiaba al store".into());
    }
    persist_noclobber_retry(temp, &dest)?;
    write_name_sidecar(&dest, &entry.file_name);
    Ok(dest)
}

/// `level.dat` (o su backup) de una carpeta de mundo, si es un archivo regular.
fn level_dat_in(dir: &Path) -> Option<PathBuf> {
    ["level.dat", "level.dat_old"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| is_regular(p))
}

/// El id de un mundo es el sha1 de su `level.dat`: dos copias del mismo mundo
/// comparten id, y al jugar la copia local el id del manifiesto no cambia.
fn world_id(world_dir: &Path) -> Result<String, String> {
    let level =
        level_dat_in(world_dir).ok_or_else(|| format!("{:?} no contiene level.dat", world_dir))?;
    compute_file_sha1(&level)
}

/// Copia recursiva de un árbol de mundo. Nunca sigue symlinks (un enlace
/// dentro del mundo no se convierte en contenido del store) y salta el
/// `session.lock` de la raíz, igual que `world_manager::copy_tree`.
fn copy_tree(source: &Path, target: &Path) -> Result<(), String> {
    let mut stack = vec![(source.to_path_buf(), target.to_path_buf())];
    while let Some((src, dst)) = stack.pop() {
        for entry in fs::read_dir(&src).map_err(|e| format!("No se pudo leer {:?}: {e}", src))? {
            let entry = entry.map_err(|e| format!("No se pudo leer {:?}: {e}", src))?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| format!("No se pudo leer {:?}: {e}", path))?;
            if is_link_metadata(&meta) {
                return Err(format!(
                    "El mundo contiene un enlace que no se copia: {:?}",
                    path
                ));
            }
            let dest = dst.join(entry.file_name());
            if meta.is_dir() {
                retry_on_blocked(|| fs::create_dir(&dest))
                    .map_err(|e| format!("No se pudo crear {:?}: {e}", dest))?;
                stack.push((path, dest));
            } else if meta.is_file() {
                if src == source && entry.file_name() == "session.lock" {
                    continue;
                }
                retry_on_blocked(|| fs::copy(&path, &dest))
                    .map_err(|e| format!("No se pudo copiar {:?}: {e}", path))?;
            } else {
                return Err(format!("{:?} no es un archivo ni una carpeta", path));
            }
        }
    }
    Ok(())
}

/// Copia atómica de un árbol: temporal junto al destino y rename final. El
/// destino no debe existir (nunca se sobrescribe una copia jugada).
fn copy_tree_atomic(source: &Path, target: &Path) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("Ruta sin carpeta padre: {:?}", target))?;
    retry_on_blocked(|| fs::create_dir_all(parent))
        .map_err(|e| format!("No se pudo crear {:?}: {e}", parent))?;
    let stage = retry_on_blocked(|| {
        tempfile::Builder::new()
            .prefix(".papi-world-")
            .tempdir_in(parent)
    })
    .map_err(|e| format!("No se pudo crear un temporal en {:?}: {e}", parent))?;
    copy_tree(source, stage.path())?;
    if fs::symlink_metadata(target).is_ok() {
        return Err(format!("Ya existe '{:?}'", target));
    }
    retry_on_blocked(|| fs::rename(stage.path(), target))
        .map_err(|e| format!("No se pudo publicar {:?}: {e}", target))?;
    Ok(())
}

fn dir_size(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.is_dir() && !is_link_metadata(&meta) {
                stack.push(entry.path());
            } else if meta.is_file() {
                total += meta.len();
            }
        }
    }
    total
}

/// Publica una carpeta de mundo como base global en `content/world/<id>/`.
/// Si esa base ya existe (mismo `level.dat`) no se reescribe: la base es lo
/// que se importó la primera vez. Devuelve el id.
pub fn publish_world(root: &Path, source: &Path, file_name: &str) -> Result<String, String> {
    let id = world_id(source)?;
    let dest = root.join("world").join(&id);
    match fs::symlink_metadata(&dest) {
        Ok(meta) if meta.is_dir() && !is_link_metadata(&meta) => {
            if world_id(&dest)? != id {
                return Err(format!(
                    "La base existente no coincide con su level.dat; no se sobrescribe: {:?}",
                    dest
                ));
            }
        }
        Ok(_) => {
            return Err(format!(
                "La base existente no es una carpeta regular: {:?}",
                dest
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let parent = dest
                .parent()
                .ok_or_else(|| format!("Ruta sin carpeta padre: {:?}", dest))?;
            retry_on_blocked(|| fs::create_dir_all(parent))
                .map_err(|e| format!("No se pudo crear {:?}: {e}", parent))?;
            let stage = retry_on_blocked(|| {
                tempfile::Builder::new()
                    .prefix(".papi-world-")
                    .tempdir_in(parent)
            })
            .map_err(|e| format!("No se pudo crear un temporal en {:?}: {e}", parent))?;
            copy_tree(source, stage.path())?;
            if let Err(e) = retry_on_blocked(|| fs::rename(stage.path(), &dest)) {
                // Otro proceso pudo publicarla; si ahora coincide, vale.
                if fs::symlink_metadata(&dest).is_err()
                    || world_id(&dest).ok().as_deref() != Some(&id)
                {
                    return Err(format!("No se pudo publicar la base {:?}: {e}", dest));
                }
            }
        }
        Err(e) => return Err(format!("No se pudo leer {:?}: {e}", dest)),
    }
    // Mismo sidecar `.name` que en los blobs de archivo: el nombre visible
    // mientras el id es un sha1 hex.
    let sidecar = format!("{}.name", dest.display());
    if fs::symlink_metadata(&sidecar).is_err() {
        let _ = fs::write(&sidecar, file_name);
    }
    Ok(id)
}

fn add_world_entry(
    game_dir: &Path,
    version: &str,
    root: &Path,
    source: &Path,
    file_name: String,
) -> Result<ContainerContentEntry, String> {
    if !is_real_dir(source) {
        return Err(format!(
            "La fuente no es una carpeta de mundo: {:?}",
            source
        ));
    }
    let mut entry = ContainerContentEntry {
        id: world_id(source)?,
        file_name,
        kind: ContentKind::World,
        enabled: true,
        added_at: now_secs(),
        link_kind: Some(LinkKind::Copy),
        source_container_id: None,
        broken: false,
        pack_locked: false,
    };
    entry.validate()?;

    let target = link_path(game_dir, version, ContentKind::World, &entry.file_name)?;
    // Adoptar un mundo suelto de este mismo contenedor: ya está en `saves/`,
    // solo se publica la base global y la copia queda donde está.
    let same_file = fs::canonicalize(source)
        .ok()
        .zip(fs::canonicalize(&target).ok())
        .is_some_and(|(a, b)| a == b);
    publish_world(root, source, &entry.file_name)?;
    if same_file {
        return Ok(entry);
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(format!(
            "Ya existe una carpeta con el nombre '{}' en el gameDir",
            entry.file_name
        ));
    }
    // Copia independiente: lo que se juegue acá nunca toca la base global.
    let blob = blob_path(root, ContentKind::World, &entry.id, &entry.file_name)?;
    copy_tree_atomic(&blob, &target)?;
    Ok(entry)
}

#[cfg(test)]
pub fn add_entry(
    game_dir: &Path,
    version: &str,
    root: &Path,
    source: &Path,
    kind: ContentKind,
    file_name: String,
    mode: LinkMode,
) -> Result<ContainerContentEntry, String> {
    add_entry_with_storage(
        game_dir,
        version,
        root,
        source,
        kind,
        file_name,
        ContentStorage::Global,
        mode,
    )
}

// `mode` solo aporta variantes en tests; la firma se comparte con producción.
#[allow(clippy::too_many_arguments)]
pub fn add_entry_with_storage(
    game_dir: &Path,
    version: &str,
    root: &Path,
    source: &Path,
    kind: ContentKind,
    file_name: String,
    storage: ContentStorage,
    mode: LinkMode,
) -> Result<ContainerContentEntry, String> {
    if kind == ContentKind::World {
        return add_world_entry(game_dir, version, root, source, file_name);
    }
    if !source.is_file() {
        return Err(format!("La fuente no es un archivo: {:?}", source));
    }
    let id = compute_file_sha1(source)?;
    let mut entry = ContainerContentEntry {
        id,
        file_name,
        kind,
        enabled: true,
        added_at: now_secs(),
        link_kind: None,
        source_container_id: None,
        broken: false,
        pack_locked: false,
    };
    entry.validate()?;

    let target = link_path(game_dir, version, kind, &entry.file_name)?;
    // Importar un archivo legacy de esta misma instancia: ya está en el
    // gameDir, solo se publica el blob y el enlace queda como la copia que es.
    let same_file = fs::canonicalize(source)
        .ok()
        .zip(fs::canonicalize(&target).ok())
        .is_some_and(|(a, b)| a == b);
    if same_file {
        if storage == ContentStorage::Global {
            publish_blob(root, source, &entry)?;
        }
        entry.link_kind = Some(LinkKind::Copy);
        return Ok(entry);
    }
    if storage == ContentStorage::Exclusive {
        if fs::symlink_metadata(&target).is_ok() {
            return Err(format!(
                "Ya existe un archivo con el nombre '{}' en el gameDir",
                entry.file_name
            ));
        }
        if let Some(parent) = target.parent() {
            retry_on_blocked(|| fs::create_dir_all(parent))
                .map_err(|e| format!("No se pudo crear {:?}: {e}", parent))?;
        }
        copy_atomic(source, &target)?;
        entry.link_kind = Some(LinkKind::Copy);
        return Ok(entry);
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(format!(
            "Ya existe un archivo con el nombre '{}' en el gameDir",
            entry.file_name
        ));
    }

    let blob = publish_blob(root, source, &entry)?;
    entry.link_kind = Some(match mode {
        LinkMode::Native => link_or_copy(&blob, &target)?,
        #[cfg(test)]
        LinkMode::Copy => link_or_copy_with(&blob, &target, |_, _| None)?,
    });
    Ok(entry)
}

/// Publica en el store un archivo recién descargado y lo reemplaza por un
/// enlace al blob (o copia si el sistema no permite enlaces).
/// Si `storage` es Exclusive, el archivo se queda en el gameDir como copia
/// y NO se publica en el store compartido.
pub fn publish_download(
    game_dir: &Path,
    version: &str,
    root: &Path,
    kind: ContentKind,
    file_name: &str,
    storage: ContentStorage,
) -> Result<ContainerContentEntry, String> {
    let target = link_path(game_dir, version, kind, file_name)?;
    let meta =
        fs::symlink_metadata(&target).map_err(|e| format!("No se pudo leer {:?}: {e}", target))?;
    if is_link_metadata(&meta) || !meta.is_file() {
        return Err(format!("{:?} no es un archivo regular", target));
    }
    let mut entry = ContainerContentEntry {
        id: compute_file_sha1(&target)?,
        file_name: file_name.to_string(),
        kind,
        enabled: true,
        added_at: now_secs(),
        link_kind: None,
        source_container_id: None,
        broken: false,
        pack_locked: false,
    };
    entry.validate()?;

    if storage == ContentStorage::Global {
        let blob_file = blob_path(root, kind, &entry.id, file_name)?;
        let existed_before = blob_file.is_file();
        let blob = publish_blob(root, &target, &entry)?;
        if !existed_before {
            // Se conserva la mtime de la descarga: el cache de metadatos de la
            // instancia se valida por (nombre, mtime, tamaño) y así el nombre
            // real del mod se resuelve también cuando entra por symlink.
            if let Ok(mtime) = fs::metadata(&target).and_then(|m| m.modified())
                && let Ok(file) = fs::OpenOptions::new().write(true).open(&blob)
            {
                let _ = file.set_modified(mtime);
            }
        }
        retry_on_blocked(|| fs::remove_file(&target))
            .map_err(|e| format!("No se pudo retirar {:?}: {e}", target))?;
        entry.link_kind = Some(link_or_copy(&blob, &target)?);
    } else {
        // Exclusive: el archivo ya está en el gameDir como copia, no se publica blob
        entry.link_kind = Some(LinkKind::Copy);
    }
    Ok(entry)
}

pub(super) fn convert_storage(
    game_dir: &Path,
    version: &str,
    root: &Path,
    manifest: &mut ContainerManifest,
    target_storage: ContentStorage,
) -> Result<StorageConversion, String> {
    if manifest.content_storage == target_storage {
        return Ok(StorageConversion {
            backups: Vec::new(),
            affected_entries: Vec::new(),
        });
    }

    struct Candidate {
        index: usize,
        entry: ContainerContentEntry,
        source: PathBuf,
        target: PathBuf,
    }
    struct Planned {
        index: usize,
        entry: ContainerContentEntry,
        target: PathBuf,
        backup: Option<tempfile::NamedTempFile>,
        staged: Option<tempfile::TempPath>,
    }

    let source_storage = manifest.content_storage;
    let mut candidates = Vec::new();
    let mut failures = Vec::new();
    for (index, entry) in manifest.entries.iter().enumerate() {
        if !matches!(
            entry.kind,
            ContentKind::Mod | ContentKind::ResourcePack | ContentKind::ShaderPack
        ) || entry.link_kind == Some(LinkKind::Legacy)
        {
            continue;
        }
        let target = match legacy_target(game_dir, version, entry) {
            Ok(path) => path,
            Err(error) => {
                failures.push(format!("{}: {error}", entry.file_name));
                continue;
            }
        };
        let meta = match fs::symlink_metadata(&target) {
            Ok(meta) => meta,
            Err(error) => {
                failures.push(format!(
                    "{}: no se pudo leer {:?}: {error}",
                    entry.file_name, target
                ));
                continue;
            }
        };
        let regular_ok = meta.is_file() && !is_link_metadata(&meta);
        let link_ok = source_storage == ContentStorage::Global && is_link_metadata(&meta);
        if !regular_ok && !link_ok {
            failures.push(format!(
                "{}: no es un archivo regular del modo actual",
                entry.file_name
            ));
            continue;
        }
        if source_storage == ContentStorage::Global && is_link_metadata(&meta) {
            let blob = match blob_path(root, entry.kind, &entry.id, &entry.file_name) {
                Ok(path) => path,
                Err(error) => {
                    failures.push(format!("{}: {error}", entry.file_name));
                    continue;
                }
            };
            let points = match fs::read_link(&target) {
                Ok(points) => points,
                Err(error) => {
                    failures.push(format!(
                        "{}: no se pudo leer el enlace: {error}",
                        entry.file_name
                    ));
                    continue;
                }
            };
            if !same_path(&resolve_link(&target, &points), &blob) {
                failures.push(format!(
                    "{}: el enlace no apunta al blob esperado",
                    entry.file_name
                ));
                continue;
            }
        }
        let id = match compute_file_sha1(&target) {
            Ok(id) => id,
            Err(error) => {
                failures.push(format!(
                    "{}: no se pudo calcular SHA-1: {error}",
                    entry.file_name
                ));
                continue;
            }
        };
        let mut updated = entry.clone();
        updated.id = id;
        candidates.push(Candidate {
            index,
            entry: updated,
            source: target.clone(),
            target,
        });
    }
    if !failures.is_empty() {
        return Err(format!(
            "No se convirtió ningún archivo: {}",
            failures.join("; ")
        ));
    }

    let mut plans = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let file_name = candidate.entry.file_name.clone();
        let staged = if target_storage == ContentStorage::Global {
            let blob = match publish_blob(root, &candidate.source, &candidate.entry) {
                Ok(blob) => blob,
                Err(error) => {
                    failures.push(format!("{}: {error}", file_name));
                    continue;
                }
            };
            match stage_blob_link(&blob, &candidate.target) {
                Ok((path, kind)) => {
                    let mut entry = candidate.entry;
                    entry.link_kind = Some(kind);
                    (path, entry)
                }
                Err(error) => {
                    failures.push(format!("{}: {error}", file_name));
                    continue;
                }
            }
        } else {
            match stage_copy(&candidate.source, &candidate.target) {
                Ok(path) => {
                    let mut entry = candidate.entry;
                    entry.link_kind = Some(LinkKind::Copy);
                    (path, entry)
                }
                Err(error) => {
                    failures.push(format!("{}: {error}", file_name));
                    continue;
                }
            }
        };
        let backup = match stage_backup(&candidate.source, &candidate.target) {
            Ok(backup) => backup,
            Err(error) => {
                failures.push(format!("{}: {error}", file_name));
                continue;
            }
        };
        plans.push(Planned {
            index: candidate.index,
            entry: staged.1,
            target: candidate.target,
            backup: Some(backup),
            staged: Some(staged.0),
        });
    }
    if !failures.is_empty() {
        return Err(format!(
            "No se convirtió ningún archivo: {}",
            failures.join("; ")
        ));
    }

    let mut applied = 0;
    while applied < plans.len() {
        let (done, pending) = plans.split_at_mut(applied);
        let plan = &mut pending[0];
        let staged = plan
            .staged
            .take()
            .expect("replacement staged before commit");
        if let Err(error) = staged.persist(&plan.target) {
            let mut rollback_errors = Vec::new();
            for previous in done.iter_mut().rev() {
                if let Some(backup) = previous.backup.take()
                    && let Err(rollback) = backup.persist(&previous.target)
                {
                    rollback_errors
                        .push(format!("{}: {}", previous.entry.file_name, rollback.error));
                }
            }
            let rollback = if rollback_errors.is_empty() {
                String::new()
            } else {
                format!("; no se pudo revertir {}", rollback_errors.join("; "))
            };
            return Err(format!(
                "{}: no se pudo reemplazar {:?}: {}{rollback}",
                plan.entry.file_name, plan.target, error.error
            ));
        }
        applied += 1;
    }

    let affected_entries = plans.iter().map(|plan| plan.index).collect();
    let backups = plans
        .iter_mut()
        .filter_map(|plan| {
            plan.backup
                .take()
                .map(|backup| (plan.target.clone(), backup))
        })
        .collect();
    for plan in plans {
        manifest.entries[plan.index] = plan.entry;
    }
    manifest.content_storage = target_storage;
    manifest.shared_with_others = false;
    Ok(StorageConversion {
        backups,
        affected_entries,
    })
}

/// Verifica que cada copia exclusiva exista y coincida con su sha1 y devuelve
/// los blobs de la biblioteca que dejó de usar este contenedor.
pub(super) fn verify_exclusive_copies(
    game_dir: &Path,
    version: &str,
    root: &Path,
    manifest: &ContainerManifest,
) -> Result<Vec<PathBuf>, String> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    for entry in &manifest.entries {
        if !matches!(
            entry.kind,
            ContentKind::Mod | ContentKind::ResourcePack | ContentKind::ShaderPack
        ) || entry.link_kind == Some(LinkKind::Legacy)
        {
            continue;
        }
        let target = legacy_target(game_dir, version, entry)?;
        let meta = fs::symlink_metadata(&target)
            .map_err(|e| format!("No se pudo verificar la copia {:?}: {e}", target))?;
        if !meta.is_file() || is_link_metadata(&meta) {
            return Err(format!(
                "La copia {:?} no es un archivo independiente",
                target
            ));
        }
        if compute_file_sha1(&target)? != entry.id {
            return Err(format!("La copia {:?} no coincide con su sha1", target));
        }
        let blob = blob_path(root, entry.kind, &entry.id, &entry.file_name)?;
        if seen.insert(blob.clone()) {
            candidates.push(blob);
        }
    }
    Ok(candidates)
}

/// Quita de la biblioteca los blobs indicados que ningún otro contenedor global
/// sigue referenciando, junto con su sidecar `.name`.
pub(super) fn remove_unreferenced_blobs(
    root: &Path,
    candidates: &[PathBuf],
    other_manifests: &[ContainerManifest],
) -> Result<usize, String> {
    let mut referenced = HashSet::new();
    for other in other_manifests {
        if other.content_storage != ContentStorage::Global {
            continue;
        }
        for entry in &other.entries {
            if !matches!(
                entry.kind,
                ContentKind::Mod | ContentKind::ResourcePack | ContentKind::ShaderPack
            ) || entry.link_kind == Some(LinkKind::Legacy)
            {
                continue;
            }
            if let Ok(blob) = blob_path(root, entry.kind, &entry.id, &entry.file_name) {
                referenced.insert(blob);
            }
        }
    }

    let mut removable = Vec::new();
    for blob in candidates {
        if referenced.contains(blob) {
            continue;
        }
        match fs::symlink_metadata(blob) {
            Ok(meta) if meta.is_file() => removable.push(blob),
            Ok(_) => {
                return Err(format!("El archivo de biblioteca {:?} no es regular", blob));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("No se pudo leer {:?}: {e}", blob)),
        }
    }

    let mut removed = 0;
    for blob in removable {
        retry_on_blocked(|| fs::remove_file(blob))
            .map_err(|e| format!("No se pudo quitar {:?}: {e}", blob))?;
        let sidecar = format!("{}.name", blob.display());
        match fs::remove_file(&sidecar) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("No se pudo quitar {:?}: {e}", sidecar)),
        }
        removed += 1;
    }
    Ok(removed)
}

fn stage_backup(source: &Path, target: &Path) -> Result<tempfile::NamedTempFile, String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("Ruta sin carpeta padre: {:?}", target))?;
    let mut backup = retry_on_blocked(|| tempfile::NamedTempFile::new_in(parent))
        .map_err(|e| format!("No se pudo crear respaldo de {:?}: {e}", target))?;
    io::copy(
        &mut fs::File::open(source).map_err(|e| format!("No se pudo abrir {:?}: {e}", source))?,
        &mut backup,
    )
    .map_err(|e| format!("No se pudo respaldar {:?}: {e}", target))?;
    backup
        .as_file()
        .sync_all()
        .map_err(|e| format!("No se pudo sincronizar el respaldo: {e}"))?;
    Ok(backup)
}

/// Quita un mundo de un contenedor: borra su copia local (activa y/o en la
/// papelera). La base global del store nunca se toca.
fn remove_world_entry(
    game_dir: &Path,
    version: &str,
    entry: &ContainerContentEntry,
) -> Result<bool, String> {
    let target = link_path(game_dir, version, ContentKind::World, &entry.file_name)?;
    let stash = world_stash_path(game_dir, &entry.file_name)?;
    let mut removed = false;
    for path in [&target, &stash] {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() && !is_link_metadata(&meta) => {
                retry_on_blocked(|| fs::remove_dir_all(path))
                    .map_err(|e| format!("No se pudo borrar {:?}: {e}", path))?;
                removed = true;
            }
            Ok(meta) if is_link_metadata(&meta) => {
                remove_link(path, &meta)
                    .map_err(|e| format!("No se pudo borrar el enlace {:?}: {e}", path))?;
                removed = true;
            }
            Ok(_) => {
                return Err(format!(
                    "{:?} no es una carpeta de mundo regular; no se borra",
                    path
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("No se pudo leer {:?}: {e}", path)),
        }
    }
    Ok(removed)
}

pub fn remove_entry(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entry: &ContainerContentEntry,
) -> Result<bool, String> {
    remove_entry_with_storage(game_dir, version, root, entry, ContentStorage::Global)
}

pub fn remove_entry_with_storage(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entry: &ContainerContentEntry,
    storage: ContentStorage,
) -> Result<bool, String> {
    // Entrada legacy antigua: quitarla del manifiesto no toca el archivo suelto.
    if entry.link_kind == Some(LinkKind::Legacy) {
        return Ok(false);
    }
    if entry.kind == ContentKind::World {
        return remove_world_entry(game_dir, version, entry);
    }
    let target = legacy_target(game_dir, version, entry)?;
    let meta = match fs::symlink_metadata(&target) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("No se pudo leer {:?}: {e}", target)),
    };

    if is_link_metadata(&meta) {
        if storage == ContentStorage::Exclusive {
            return Err(format!(
                "El archivo exclusivo {:?} no es una copia independiente; no se borra",
                target
            ));
        }
        let blob = blob_path(root, entry.kind, &entry.id, &entry.file_name)?;
        let points = fs::read_link(&target)
            .map_err(|e| format!("No se pudo leer el enlace {:?}: {e}", target))?;
        let resolved = if points.is_absolute() {
            points
        } else {
            target
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .join(points)
        };
        if !same_path(&resolved, &blob) {
            return Err(format!(
                "El enlace {:?} no apunta al store; no se borra",
                target
            ));
        }
        remove_link(&target, &meta)
            .map_err(|e| format!("No se pudo borrar el enlace {:?}: {e}", target))?;
    } else if meta.is_file() {
        let actual = compute_file_sha1(&target)?;
        if actual != entry.id {
            return Err(format!(
                "El archivo {:?} cambió desde que se agregó; no se borra",
                target
            ));
        }
        retry_on_blocked(|| fs::remove_file(&target))
            .map_err(|e| format!("No se pudo borrar {:?}: {e}", target))?;
    } else {
        return Err(format!("{:?} no es un archivo ni un enlace", target));
    }
    Ok(true)
}

#[derive(Default)]
struct DeployStats {
    symlink: u64,
    hardlink: u64,
    copy: u64,
    hashed: u64,
}

impl DeployStats {
    fn count_kind(&mut self, kind: LinkKind) {
        match kind {
            LinkKind::Symlink => self.symlink += 1,
            LinkKind::Hardlink => self.hardlink += 1,
            LinkKind::Copy | LinkKind::Legacy => self.copy += 1,
        }
    }
}

const SHA1_CACHE_VERSION: u8 = 1;

#[derive(Serialize, Deserialize)]
struct Sha1CacheEntry {
    size: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
    sha1: String,
}

fn mtime_parts(meta: &fs::Metadata) -> Option<(u64, u32)> {
    let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((since.as_secs(), since.subsec_nanos()))
}

fn cache_key(target: &Path) -> String {
    target.to_string_lossy().into_owned()
}

static SHA1_CACHE_LOCK: Mutex<()> = Mutex::new(());

pub(super) struct Sha1DiskCache {
    repo: ablage::Repo,
    path: PathBuf,
    dirty: bool,
}

impl Sha1DiskCache {
    pub(super) fn load(path: &Path) -> Self {
        if let Some(parent) = path.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            warn!(
                "No se pudo crear la carpeta de caché SHA1 {:?}: {e}",
                parent
            );
        }
        Self {
            repo: ablage::Repo::open(path),
            path: path.to_path_buf(),
            dirty: false,
        }
    }

    fn lookup(&self, target: &Path, meta: &fs::Metadata) -> Option<String> {
        let entry = self.repo.get(&cache_key(target))?;
        if entry.version != SHA1_CACHE_VERSION {
            return None;
        }
        let cached = postcard::from_bytes::<Sha1CacheEntry>(&entry.data).ok()?;
        (cached.size == meta.len()
            && Some((cached.mtime_secs, cached.mtime_nanos)) == mtime_parts(meta))
        .then_some(cached.sha1)
    }

    pub(super) fn is_valid(&self, target: &Path, meta: &fs::Metadata, expected: &str) -> bool {
        self.lookup(target, meta).as_deref() == Some(expected)
    }

    pub(super) fn record(&mut self, target: &Path, meta: &fs::Metadata, sha1: &str) {
        let Some((mtime_secs, mtime_nanos)) = mtime_parts(meta) else {
            return;
        };
        let Ok(data) = postcard::to_stdvec(&Sha1CacheEntry {
            size: meta.len(),
            mtime_secs,
            mtime_nanos,
            sha1: sha1.to_string(),
        }) else {
            return;
        };
        self.repo.put(
            cache_key(target),
            ablage::Entry {
                version: SHA1_CACHE_VERSION,
                fingerprint: 0,
                data,
            },
        );
        self.dirty = true;
    }

    fn invalidate(&mut self, target: &Path) {
        self.repo.remove(&cache_key(target));
        self.dirty = true;
    }

    pub(super) fn save(mut self) {
        if !self.dirty {
            return;
        }
        if let Err(e) = self.repo.flush() {
            warn!("No se pudo guardar la caché SHA1 en {:?}: {e}", self.path);
        }
    }
}

/// Despliega el manifiesto en el gameDir: enlaza lo habilitado y quita los
/// enlaces de lo deshabilitado.
///
/// Los problemas con el contenido en sí (blob faltante, enlace ajeno, archivo
/// editado) vuelven como warnings y no impiden el arranque. Un fallo de E/S al
/// crear o escribir dentro del gameDir sí aborta con `Err`.
#[cfg(test)]
pub fn deploy(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entries: &[ContainerContentEntry],
) -> Result<Vec<String>, String> {
    deploy_with_storage(game_dir, version, root, entries, ContentStorage::Global)
}

pub fn deploy_with_storage(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entries: &[ContainerContentEntry],
    storage: ContentStorage,
) -> Result<Vec<String>, String> {
    let cache_path = PathManager::get()
        .cache_subdir("container-sha1")
        .join("sha1.crep");
    deploy_with_cache_storage(game_dir, version, root, entries, storage, &cache_path)
}

#[cfg(test)]
pub(super) fn deploy_with_cache(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entries: &[ContainerContentEntry],
    cache_path: &Path,
) -> Result<Vec<String>, String> {
    deploy_with_cache_storage(
        game_dir,
        version,
        root,
        entries,
        ContentStorage::Global,
        cache_path,
    )
}

fn deploy_with_cache_storage(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entries: &[ContainerContentEntry],
    storage: ContentStorage,
    cache_path: &Path,
) -> Result<Vec<String>, String> {
    let _guard = SHA1_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = Sha1DiskCache::load(cache_path);
    let started = Instant::now();
    let mut stats = DeployStats::default();
    let mut warnings = Vec::new();
    for entry in entries {
        if entry.kind == ContentKind::Unknown {
            continue;
        }
        // Lo legacy ya vive suelto en el gameDir: deploy no lo crea, mueve ni borra;
        // acá solo se avisa si el archivo falta.
        if entry.link_kind == Some(LinkKind::Legacy) {
            if entry.enabled && entry_broken(root, game_dir, version, storage, entry) {
                warnings.push(format!(
                    "Falta el archivo legacy {:?} en el gameDir",
                    entry.file_name
                ));
            }
            continue;
        }
        if entry.kind == ContentKind::World {
            let result = if entry.enabled {
                ensure_world_active(game_dir, version, root, entry)
            } else {
                stash_world(game_dir, version, entry)
            };
            match result? {
                LinkCheck::Ready => {}
                LinkCheck::Warning(w) => warnings.push(w),
            }
            continue;
        }
        if storage == ContentStorage::Exclusive {
            match ensure_exclusive_entry(game_dir, version, entry)? {
                LinkCheck::Ready => {}
                LinkCheck::Warning(w) => warnings.push(w),
            }
            continue;
        }
        if entry.enabled {
            match ensure_link(game_dir, version, root, entry, &mut stats, &mut cache)? {
                LinkCheck::Ready => {}
                LinkCheck::Warning(w) => warnings.push(w),
            }
        } else if let Err(e) = remove_entry(game_dir, version, root, entry) {
            warnings.push(e);
        }
    }
    cache.save();
    info!(
        "deploy: symlink={} hardlink={} copy={} hashed={} elapsed_ms={}",
        stats.symlink,
        stats.hardlink,
        stats.copy,
        stats.hashed,
        started.elapsed().as_millis()
    );
    Ok(warnings)
}

fn resolve_link(target: &Path, points: &Path) -> PathBuf {
    let resolved = if points.is_absolute() {
        points.to_path_buf()
    } else {
        target
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(points)
    };
    // Windows devuelve el destino de una junction con prefijo `\\?\`.
    #[cfg(windows)]
    if let Some(text) = resolved.to_str() {
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    resolved
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Quita el enlace sin seguir su destino. En Windows una junction o symlink de
/// carpeta se elimina con `remove_dir` (quita el reparse point, no el destino).
fn remove_link(target: &Path, meta: &fs::Metadata) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
        if meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return retry_on_blocked(|| fs::remove_dir(target));
        }
    }
    let _ = meta;
    retry_on_blocked(|| fs::remove_file(target))
}

enum LinkCheck {
    Ready,
    Warning(String),
}

fn ensure_exclusive_entry(
    game_dir: &Path,
    version: &str,
    entry: &ContainerContentEntry,
) -> Result<LinkCheck, String> {
    let normal = link_path(game_dir, version, entry.kind, &entry.file_name)?;
    let disabled_name = format!("{}.disabled", entry.file_name);
    let disabled = link_path(game_dir, version, entry.kind, &disabled_name)?;
    let (target, alternate) = if entry.enabled {
        (&normal, &disabled)
    } else {
        (&disabled, &normal)
    };
    match fs::symlink_metadata(target) {
        Ok(meta) if is_link_metadata(&meta) => {
            return Ok(LinkCheck::Warning(format!(
                "El archivo exclusivo {:?} es un enlace; no se modifica",
                target
            )));
        }
        Ok(meta) if meta.is_file() => {
            return Ok(match compute_file_sha1(target) {
                Ok(actual) if actual == entry.id => LinkCheck::Ready,
                _ => LinkCheck::Warning(format!(
                    "El archivo exclusivo {:?} no coincide con el manifiesto",
                    target
                )),
            });
        }
        Ok(_) => {
            return Ok(LinkCheck::Warning(format!(
                "{:?} no es un archivo regular",
                target
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Ok(LinkCheck::Warning(format!(
                "No se pudo leer {:?}: {error}",
                target
            )));
        }
    }
    match fs::symlink_metadata(alternate) {
        Ok(meta) if is_link_metadata(&meta) || !meta.is_file() => {
            return Ok(LinkCheck::Warning(format!(
                "{:?} no es una copia exclusiva regular",
                alternate
            )));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(LinkCheck::Warning(format!(
                "Falta el archivo exclusivo {:?}",
                target
            )));
        }
        Err(error) => {
            return Ok(LinkCheck::Warning(format!(
                "No se pudo leer {:?}: {error}",
                alternate
            )));
        }
    }
    if compute_file_sha1(alternate).ok().as_deref() != Some(&entry.id) {
        return Ok(LinkCheck::Warning(format!(
            "El archivo exclusivo {:?} no coincide con el manifiesto",
            alternate
        )));
    }
    retry_on_blocked(|| fs::rename(alternate, target))
        .map_err(|error| format!("No se pudo ajustar el estado de {:?}: {error}", target))?;
    Ok(LinkCheck::Ready)
}

fn ensure_link(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entry: &ContainerContentEntry,
    stats: &mut DeployStats,
    cache: &mut Sha1DiskCache,
) -> Result<LinkCheck, String> {
    let blob = blob_path(root, entry.kind, &entry.id, &entry.file_name)?;
    let target = link_path(game_dir, version, entry.kind, &entry.file_name)?;

    if let Ok(meta) = fs::symlink_metadata(&target) {
        if is_link_metadata(&meta) {
            stats.count_kind(LinkKind::Symlink);
            let points = fs::read_link(&target)
                .map_err(|e| format!("No se pudo leer el enlace {:?}: {e}", target))?;
            if same_path(&resolve_link(&target, &points), &blob) {
                if blob.is_file() {
                    return Ok(LinkCheck::Ready);
                }
                return Ok(LinkCheck::Warning(format!(
                    "Falta el blob del store para {:?}",
                    target
                )));
            }
            return Ok(LinkCheck::Warning(format!(
                "El enlace {:?} no apunta al store; no se toca",
                target
            )));
        }
        if meta.is_file() {
            stats.count_kind(match entry.link_kind {
                Some(LinkKind::Hardlink) => LinkKind::Hardlink,
                _ => LinkKind::Copy,
            });
            if cache.is_valid(&target, &meta, &entry.id) {
                return Ok(LinkCheck::Ready);
            }
            stats.hashed += 1;
            return match compute_file_sha1(&target) {
                Ok(actual) if actual == entry.id => {
                    cache.record(&target, &meta, &actual);
                    Ok(LinkCheck::Ready)
                }
                _ => {
                    cache.invalidate(&target);
                    Ok(LinkCheck::Warning(format!(
                        "El archivo {:?} no coincide con el manifiesto; no se toca",
                        target
                    )))
                }
            };
        }
        return Ok(LinkCheck::Warning(format!(
            "{:?} no es un archivo ni un enlace",
            target
        )));
    }

    if !blob.is_file() {
        return Ok(LinkCheck::Warning(format!(
            "Falta el blob del store para {:?}",
            target
        )));
    }
    let kind = link_or_copy(&blob, &target)
        .map_err(|e| format!("No se pudo escribir en el gameDir: {e}"))?;
    stats.count_kind(kind);
    Ok(LinkCheck::Ready)
}

/// Mundo activado: su copia debe estar en `saves/`. Se mueve desde la
/// papelera si estaba desactivado; si no hay copia local, se copia desde la
/// base global. Una copia ya presente nunca se sobrescribe (es lo jugado).
fn ensure_world_active(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entry: &ContainerContentEntry,
) -> Result<LinkCheck, String> {
    let target = link_path(game_dir, version, ContentKind::World, &entry.file_name)?;
    let stash = world_stash_path(game_dir, &entry.file_name)?;
    if is_real_dir(&target) {
        return Ok(LinkCheck::Ready);
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Ok(LinkCheck::Warning(format!(
            "{:?} no es una carpeta de mundo regular; no se toca",
            target
        )));
    }
    if is_real_dir(&stash) {
        if let Some(parent) = target.parent() {
            retry_on_blocked(|| fs::create_dir_all(parent))
                .map_err(|e| format!("No se pudo crear {:?}: {e}", parent))?;
        }
        retry_on_blocked(|| fs::rename(&stash, &target))
            .map_err(|e| format!("No se pudo reactivar {:?}: {e}", target))?;
        return Ok(LinkCheck::Ready);
    }
    let blob = blob_path(root, ContentKind::World, &entry.id, &entry.file_name)?;
    if !is_real_dir(&blob) {
        return Ok(LinkCheck::Warning(format!(
            "Falta el mundo del store para {:?}",
            target
        )));
    }
    copy_tree_atomic(&blob, &target)
        .map_err(|e| format!("No se pudo escribir en el gameDir: {e}"))?;
    Ok(LinkCheck::Ready)
}

/// Mundo desactivado: su copia se mueve a la papelera interna para que
/// Minecraft no lo liste, conservando el progreso de este contenedor.
fn stash_world(
    game_dir: &Path,
    version: &str,
    entry: &ContainerContentEntry,
) -> Result<LinkCheck, String> {
    let target = link_path(game_dir, version, ContentKind::World, &entry.file_name)?;
    let stash = world_stash_path(game_dir, &entry.file_name)?;
    match fs::symlink_metadata(&target) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(LinkCheck::Ready),
        Err(e) => {
            return Ok(LinkCheck::Warning(format!(
                "No se pudo leer {:?}: {e}",
                target
            )));
        }
        Ok(meta) if !meta.is_dir() || is_link_metadata(&meta) => {
            return Ok(LinkCheck::Warning(format!(
                "{:?} no es una carpeta de mundo regular; no se toca",
                target
            )));
        }
        Ok(_) => {}
    }
    if fs::symlink_metadata(&stash).is_ok() {
        return Ok(LinkCheck::Warning(format!(
            "Ya hay una copia desactivada de {:?}; no se toca",
            target
        )));
    }
    if let Some(parent) = stash.parent()
        && let Err(e) = retry_on_blocked(|| fs::create_dir_all(parent))
    {
        return Ok(LinkCheck::Warning(format!(
            "No se pudo crear {:?}: {e}",
            parent
        )));
    }
    match retry_on_blocked(|| fs::rename(&target, &stash)) {
        Ok(()) => Ok(LinkCheck::Ready),
        Err(e) => Ok(LinkCheck::Warning(format!(
            "No se pudo desactivar {:?}: {e}",
            target
        ))),
    }
}

#[derive(Debug, Clone)]
pub struct InstanceScan {
    pub id: String,
    pub name: String,
    pub game_dir: PathBuf,
    pub version: String,
    pub manifest: ContainerManifest,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableContent {
    pub id: String,
    pub file_name: String,
    pub kind: ContentKind,
    pub size: u64,
    pub origin: ContentOrigin,
    pub instance_id: Option<String>,
    pub instance_name: Option<String>,
    pub legacy: bool,
    pub exclusive: bool,
    pub shared: bool,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentOrigin {
    Store,
    Instance,
}

fn is_ignored(name: &str) -> bool {
    name.starts_with('.') || name.ends_with(".crep")
}

fn store_id(file_name: &str) -> Option<String> {
    let stem = Path::new(file_name)
        .file_stem()?
        .to_str()?
        .to_ascii_lowercase();
    if stem.len() == 40 && stem.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(stem)
    } else {
        None
    }
}

fn mod_name_from_metadata(path: &Path, ext: &str) -> Option<String> {
    let meta = crate::services::AddonManager::get_mod_metadata_only(path)?;
    let raw = match meta.version.as_deref().filter(|v| !v.is_empty()) {
        Some(v) => format!("{}-{v}", meta.name),
        None => meta.name,
    };
    let clean: String = raw
        .chars()
        .map(|c| {
            if matches!(
                c,
                '/' | '\\' | '\0' | '<' | '>' | ':' | '"' | '|' | '?' | '*'
            ) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_matches('.').trim();
    if clean.is_empty() {
        return None;
    }
    Some(format!("{clean}.{ext}"))
}

fn scan_sha1(path: &Path, cache: &mut Option<Sha1DiskCache>) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("No se pudo leer {:?}: {e}", path))?;
    if let Some(cache) = cache.as_mut()
        && let Some(sha1) = cache.lookup(path, &meta)
    {
        return Ok(sha1);
    }
    let sha1 = compute_file_sha1_cached(path)?;
    if let Some(cache) = cache.as_mut() {
        cache.record(path, &meta, &sha1);
    }
    Ok(sha1)
}

#[cfg(test)]
pub fn scan_available(root: &Path, instances: Vec<InstanceScan>) -> Vec<AvailableContent> {
    let mut cache = None;
    scan_available_inner(root, instances, &mut cache)
}

pub(super) fn scan_available_cached(
    root: &Path,
    instances: Vec<InstanceScan>,
    cache_path: &Path,
) -> Vec<AvailableContent> {
    let _guard = SHA1_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = Some(Sha1DiskCache::load(cache_path));
    let out = scan_available_inner(root, instances, &mut cache);
    if let Some(cache) = cache {
        cache.save();
    }
    out
}

fn scan_available_inner(
    root: &Path,
    instances: Vec<InstanceScan>,
    cache: &mut Option<Sha1DiskCache>,
) -> Vec<AvailableContent> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut seen_exclusive = HashSet::new();
    let mut display_names: HashMap<String, String> = HashMap::new();
    for instance in &instances {
        for entry in &instance.manifest.entries {
            display_names
                .entry(entry.id.clone())
                .or_insert_with(|| entry.file_name.clone());
        }
    }

    for kind in [
        ContentKind::Mod,
        ContentKind::ResourcePack,
        ContentKind::ShaderPack,
    ] {
        let Ok(entries) = fs::read_dir(root.join(kind.dir_name().unwrap_or_default())) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".name") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let Some(id) = store_id(&name) else { continue };
            if !seen.insert(id.clone()) {
                continue;
            }
            let ext = Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("jar");
            let original_name = fs::read_to_string(format!("{}.name", entry.path().display()))
                .ok()
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .or_else(|| {
                    if kind != ContentKind::Mod {
                        return None;
                    }
                    let resolved = mod_name_from_metadata(&entry.path(), ext)?;
                    write_name_sidecar(&entry.path(), &resolved);
                    Some(resolved)
                });
            out.push(AvailableContent {
                file_name: original_name
                    .or_else(|| display_names.get(&id).cloned())
                    .unwrap_or_else(|| format!("mod-{}.{ext}", &id[..8.min(id.len())])),
                id,
                kind,
                size: meta.len(),
                origin: ContentOrigin::Store,
                instance_id: None,
                instance_name: None,
                legacy: false,
                exclusive: false,
                shared: false,
                path: entry.path(),
            });
        }
    }

    // Bases de mundos del store: carpetas `<sha1>` junto a su sidecar `.name`.
    if let Ok(entries) = fs::read_dir(root.join("world")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_real_dir(&entry.path()) {
                continue;
            }
            let Some(id) = store_id(&name) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            let original_name = fs::read_to_string(format!("{}.name", entry.path().display()))
                .ok()
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty());
            out.push(AvailableContent {
                file_name: original_name
                    .or_else(|| display_names.get(&id).cloned())
                    .unwrap_or_else(|| name.clone()),
                id,
                kind: ContentKind::World,
                size: dir_size(&entry.path()),
                origin: ContentOrigin::Store,
                instance_id: None,
                instance_name: None,
                legacy: false,
                exclusive: false,
                shared: false,
                path: entry.path(),
            });
        }
    }

    for instance in &instances {
        if instance.manifest.content_storage != ContentStorage::Exclusive {
            continue;
        }
        for entry in &instance.manifest.entries {
            if !matches!(
                entry.kind,
                ContentKind::Mod | ContentKind::ResourcePack | ContentKind::ShaderPack
            ) || entry.link_kind == Some(LinkKind::Legacy)
            {
                continue;
            }
            let normal = link_path(
                &instance.game_dir,
                &instance.version,
                entry.kind,
                &entry.file_name,
            );
            let disabled_name = format!("{}.disabled", entry.file_name);
            let disabled = link_path(
                &instance.game_dir,
                &instance.version,
                entry.kind,
                &disabled_name,
            );
            let preferred = if entry.enabled { &normal } else { &disabled };
            let alternate = if entry.enabled { &disabled } else { &normal };
            let Ok(preferred) = preferred else { continue };
            let Ok(alternate) = alternate else { continue };
            let path = if is_regular(preferred) {
                preferred
            } else if is_regular(alternate) {
                alternate
            } else {
                continue;
            };
            let id = entry.id.clone();
            // El store no puede ocultar la copia exclusiva de este contenedor:
            // el mismo sha1 en ambos lados se resuelve en el frontend.
            if !seen_exclusive.insert(id.clone()) {
                continue;
            }
            seen.insert(id.clone());
            let Ok(size) = fs::metadata(path).map(|meta| meta.len()) else {
                continue;
            };
            out.push(AvailableContent {
                id,
                file_name: entry.file_name.clone(),
                kind: entry.kind,
                size,
                origin: ContentOrigin::Instance,
                instance_id: Some(instance.id.clone()),
                instance_name: Some(instance.name.clone()),
                legacy: false,
                exclusive: true,
                shared: instance.manifest.shared_with_others,
                path: path.to_path_buf(),
            });
        }
    }

    for instance in &instances {
        for kind in [
            ContentKind::Mod,
            ContentKind::ResourcePack,
            ContentKind::ShaderPack,
        ] {
            let dir = instance.game_dir.join(pack_dir::physical_pack_dir(
                &instance.version,
                kind.dir_name().unwrap_or_default(),
            ));
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if is_ignored(&name) {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                    continue;
                };
                if meta.is_dir() {
                    continue;
                }
                if instance.manifest.entries.iter().any(|e| {
                    e.kind == kind
                        && (e.file_name == name || format!("{}.disabled", e.file_name) == name)
                }) {
                    continue;
                }
                if is_link_metadata(&meta) {
                    let Ok(points) = fs::read_link(entry.path()) else {
                        continue;
                    };
                    let resolved = if points.is_absolute() {
                        points
                    } else {
                        entry
                            .path()
                            .parent()
                            .unwrap_or_else(|| Path::new(""))
                            .join(points)
                    };
                    if resolved.starts_with(root) {
                        continue;
                    }
                }
                let Ok(id) = scan_sha1(&entry.path(), cache) else {
                    continue;
                };
                if !seen.insert(id.clone()) {
                    continue;
                }
                out.push(AvailableContent {
                    id,
                    file_name: name,
                    kind,
                    size: fs::metadata(entry.path()).map(|m| m.len()).unwrap_or(0),
                    origin: ContentOrigin::Instance,
                    instance_id: Some(instance.id.clone()),
                    instance_name: Some(instance.name.clone()),
                    legacy: true,
                    exclusive: false,
                    shared: false,
                    path: entry.path(),
                });
            }
        }
    }

    for instance in &instances {
        let saves = instance.game_dir.join("saves");
        let Ok(entries) = fs::read_dir(&saves) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if is_ignored(&name) || name.starts_with(".cubic-world-") {
                continue;
            }
            if !is_real_dir(&entry.path()) {
                continue;
            }
            if instance
                .manifest
                .entries
                .iter()
                .any(|e| e.kind == ContentKind::World && e.file_name == name)
            {
                continue;
            }
            let Some(level) = level_dat_in(&entry.path()) else {
                continue;
            };
            let Ok(id) = scan_sha1(&level, cache) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            out.push(AvailableContent {
                id,
                file_name: name,
                kind: ContentKind::World,
                size: dir_size(&entry.path()),
                origin: ContentOrigin::Instance,
                instance_id: Some(instance.id.clone()),
                instance_name: Some(instance.name.clone()),
                legacy: true,
                exclusive: false,
                shared: false,
                path: entry.path(),
            });
        }
    }

    out.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    out
}
