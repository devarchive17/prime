use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::path_manager::PathManager;
use crate::services::{compute_file_sha1, compute_file_sha1_cached, pack_dir};

use super::model::{ContainerContentEntry, ContainerManifest, ContentKind, LinkKind};

/// Estrategia de enlace, inyectable para poder probar cada fallback.
#[derive(Debug, Clone, Copy)]
pub struct Linker {
    pub symlink: bool,
    pub hardlink: bool,
}

impl Default for Linker {
    fn default() -> Self {
        Self {
            symlink: true,
            hardlink: true,
        }
    }
}

impl Linker {
    pub fn create(&self, blob: &Path, target: &Path) -> Result<LinkKind, String> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("No se pudo crear {:?}: {e}", parent))?;
        }
        if self.symlink && create_symlink(blob, target).is_ok() {
            return Ok(LinkKind::Symlink);
        }
        if self.hardlink && fs::hard_link(blob, target).is_ok() {
            return Ok(LinkKind::Hardlink);
        }
        copy_atomic(blob, target)?;
        Ok(LinkKind::Copy)
    }
}

#[cfg(unix)]
fn create_symlink(blob: &Path, target: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(blob, target)
}

#[cfg(windows)]
fn create_symlink(blob: &Path, target: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(blob, target)
}

#[cfg(not(any(unix, windows)))]
fn create_symlink(_blob: &Path, _target: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symlinks no soportados",
    ))
}

fn copy_atomic(blob: &Path, target: &Path) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("Ruta sin carpeta padre: {:?}", target))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("No se pudo crear un temporal en {:?}: {e}", parent))?;
    io::copy(
        &mut fs::File::open(blob).map_err(|e| e.to_string())?,
        &mut temp,
    )
    .map_err(|e| format!("No se pudo copiar {:?}: {e}", blob))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| format!("No se pudo sincronizar la copia: {e}"))?;
    temp.persist_noclobber(target)
        .map_err(|e| format!("No se pudo publicar {:?}: {}", target, e.error))?;
    Ok(())
}

pub fn content_root() -> PathBuf {
    PathManager::get().get_shared_dir().join("content")
}

/// `true` si el blob del store no existe (enlace roto o contenido sin desplegar).
pub fn is_broken(root: &Path, entry: &ContainerContentEntry) -> bool {
    match blob_path(root, entry.kind, &entry.id, &entry.file_name) {
        Ok(blob) => !blob.is_file(),
        Err(_) => true,
    }
}

/// Como `is_broken`, pero para entradas locales mira el archivo del gameDir.
pub fn entry_broken(
    root: &Path,
    game_dir: &Path,
    version: &str,
    entry: &ContainerContentEntry,
) -> bool {
    if entry.link_kind == Some(LinkKind::Local) {
        return match local_target(game_dir, version, entry) {
            Ok(target) => !is_regular(&target),
            Err(_) => true,
        };
    }
    is_broken(root, entry)
}

fn is_regular(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.is_file() && !m.file_type().is_symlink())
        .unwrap_or(false)
}

/// Ruta real de una entrada local: el nombre tal cual o con `.disabled`
/// (lo deja el toggle de Cubic para mods).
fn local_target(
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

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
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
    fs::create_dir_all(parent).map_err(|e| format!("No se pudo crear {:?}: {e}", parent))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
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
    temp.persist_noclobber(&dest)
        .map_err(|e| format!("No se pudo publicar el blob {:?}: {}", dest, e.error))?;
    Ok(dest)
}

pub fn add_entry(
    game_dir: &Path,
    version: &str,
    root: &Path,
    source: &Path,
    kind: ContentKind,
    file_name: String,
    linker: Linker,
) -> Result<ContainerContentEntry, String> {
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
        broken: false,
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
        publish_blob(root, source, &entry)?;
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
    entry.link_kind = Some(linker.create(&blob, &target)?);
    Ok(entry)
}

/// Registra un archivo ya presente en el gameDir como local (descarga local
/// o adopción de un legacy): no se mueve ni se publica blob.
pub fn register_local(
    game_dir: &Path,
    version: &str,
    kind: ContentKind,
    file_name: &str,
) -> Result<ContainerContentEntry, String> {
    let probe = ContainerContentEntry {
        id: "0".repeat(40),
        file_name: file_name.to_string(),
        kind,
        enabled: true,
        added_at: now_secs(),
        link_kind: Some(LinkKind::Local),
        broken: false,
    };
    let target = link_path(game_dir, version, kind, file_name)?;
    let meta =
        fs::symlink_metadata(&target).map_err(|e| format!("No se pudo leer {:?}: {e}", target))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("{:?} no es un archivo regular", target));
    }
    let mut entry = probe;
    entry.id = compute_file_sha1(&target)?;
    entry.validate()?;
    Ok(entry)
}

/// Publica en el store un archivo recién descargado al gameDir y lo
/// reemplaza por el enlace (symlink → hardlink → copia).
pub fn register_global(
    game_dir: &Path,
    version: &str,
    root: &Path,
    kind: ContentKind,
    file_name: &str,
    linker: Linker,
) -> Result<ContainerContentEntry, String> {
    let target = link_path(game_dir, version, kind, file_name)?;
    let meta =
        fs::symlink_metadata(&target).map_err(|e| format!("No se pudo leer {:?}: {e}", target))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("{:?} no es un archivo regular", target));
    }
    let mut entry = ContainerContentEntry {
        id: compute_file_sha1(&target)?,
        file_name: file_name.to_string(),
        kind,
        enabled: true,
        added_at: now_secs(),
        link_kind: None,
        broken: false,
    };
    entry.validate()?;
    let blob = publish_blob(root, &target, &entry)?;
    fs::remove_file(&target).map_err(|e| format!("No se pudo reemplazar {:?}: {e}", target))?;
    entry.link_kind = Some(linker.create(&blob, &target)?);
    Ok(entry)
}

fn remove_local(
    game_dir: &Path,
    version: &str,
    entry: &ContainerContentEntry,
) -> Result<bool, String> {
    let target = local_target(game_dir, version, entry)?;
    let meta = match fs::symlink_metadata(&target) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("No se pudo leer {:?}: {e}", target)),
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!(
            "{:?} no es un archivo regular; no se borra",
            target
        ));
    }
    let actual = compute_file_sha1(&target)?;
    if actual != entry.id {
        return Err(format!(
            "El archivo {:?} cambió desde que se agregó; no se borra",
            target
        ));
    }
    fs::remove_file(&target).map_err(|e| format!("No se pudo borrar {:?}: {e}", target))?;
    Ok(true)
}

pub fn remove_entry(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entry: &ContainerContentEntry,
) -> Result<bool, String> {
    if entry.link_kind == Some(LinkKind::Local) {
        return remove_local(game_dir, version, entry);
    }
    let target = link_path(game_dir, version, entry.kind, &entry.file_name)?;
    let meta = match fs::symlink_metadata(&target) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("No se pudo leer {:?}: {e}", target)),
    };

    if meta.file_type().is_symlink() {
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
        if resolved != blob {
            return Err(format!(
                "El enlace {:?} no apunta al store; no se borra",
                target
            ));
        }
        fs::remove_file(&target)
            .map_err(|e| format!("No se pudo borrar el enlace {:?}: {e}", target))?;
    } else if meta.is_file() {
        let actual = compute_file_sha1(&target)?;
        if actual != entry.id {
            return Err(format!(
                "El archivo {:?} cambió desde que se agregó; no se borra",
                target
            ));
        }
        fs::remove_file(&target).map_err(|e| format!("No se pudo borrar {:?}: {e}", target))?;
    } else {
        return Err(format!("{:?} no es un archivo ni un enlace", target));
    }
    Ok(true)
}

/// Despliega el manifiesto en el gameDir: enlaza lo habilitado y quita los
/// enlaces de lo deshabilitado.
///
/// Los problemas con el contenido en sí (blob faltante, enlace ajeno, archivo
/// editado) vuelven como warnings y no impiden el arranque. Un fallo de E/S al
/// crear o escribir dentro del gameDir sí aborta con `Err`.
pub fn deploy(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entries: &[ContainerContentEntry],
) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    for entry in entries {
        if entry.kind == ContentKind::Unknown {
            continue;
        }
        // Lo local ya vive en el gameDir: deploy no lo crea, mueve ni borra.
        // Activar/desactivar es el rename `.disabled` de Cubic (mods) y el
        // options.txt (resourcepacks); acá solo se avisa si el archivo falta.
        if entry.link_kind == Some(LinkKind::Local) {
            if entry.enabled && entry_broken(root, game_dir, version, entry) {
                warnings.push(format!(
                    "Falta el archivo local {:?} en el gameDir",
                    entry.file_name
                ));
            }
            continue;
        }
        if entry.enabled {
            match ensure_link(game_dir, version, root, entry)? {
                LinkCheck::Ready => {}
                LinkCheck::Warning(w) => warnings.push(w),
            }
        } else if let Err(e) = remove_entry(game_dir, version, root, entry) {
            warnings.push(e);
        }
    }
    Ok(warnings)
}

fn resolve_link(target: &Path, points: &Path) -> PathBuf {
    if points.is_absolute() {
        points.to_path_buf()
    } else {
        target
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(points)
    }
}

enum LinkCheck {
    Ready,
    Warning(String),
}

fn ensure_link(
    game_dir: &Path,
    version: &str,
    root: &Path,
    entry: &ContainerContentEntry,
) -> Result<LinkCheck, String> {
    let blob = blob_path(root, entry.kind, &entry.id, &entry.file_name)?;
    let target = link_path(game_dir, version, entry.kind, &entry.file_name)?;

    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            let points = fs::read_link(&target)
                .map_err(|e| format!("No se pudo leer el enlace {:?}: {e}", target))?;
            if resolve_link(&target, &points) == blob {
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
            return match compute_file_sha1(&target) {
                Ok(actual) if actual == entry.id => Ok(LinkCheck::Ready),
                _ => Ok(LinkCheck::Warning(format!(
                    "El archivo {:?} no coincide con el manifiesto; no se toca",
                    target
                ))),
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
    Linker::default()
        .create(&blob, &target)
        .map_err(|e| format!("No se pudo escribir en el gameDir: {e}"))?;
    Ok(LinkCheck::Ready)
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

pub fn scan_available(root: &Path, instances: Vec<InstanceScan>) -> Vec<AvailableContent> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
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
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(id) = store_id(&name) else { continue };
            if !seen.insert(id.clone()) {
                continue;
            }
            out.push(AvailableContent {
                file_name: display_names.get(&id).cloned().unwrap_or(name),
                id,
                kind,
                size: meta.len(),
                origin: ContentOrigin::Store,
                instance_id: None,
                instance_name: None,
                legacy: false,
                path: entry.path(),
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
                if meta.file_type().is_symlink() {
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
                let Ok(id) = compute_file_sha1_cached(&entry.path()) else {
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
                    path: entry.path(),
                });
            }
        }
    }

    out.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    out
}
