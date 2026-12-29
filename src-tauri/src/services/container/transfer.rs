//! Importación/exportación de contenedores entre PAPI y otros launchers.
//!
//! Formatos soportados al importar:
//! - ZIP Legacy de Papi Launcher (`pack_info.json` + carpetas del juego).
//! - Modpacks `.mrpack` de Modrinth (`modrinth.index.json`).
//! - Modpacks ZIP de CurseForge (`manifest.json`).
//!
//! Al exportar se genera el ZIP Legacy, compatible con el importador de
//! Papi Launcher Legacy, que solo lee `mods/`, `resourcepacks/`,
//! `shaderpacks/`, `config/` y `saves/`.

use super::model::{ContainerContentEntry, ContentKind, ContentStorage};
use super::store::{self, LinkMode};
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zellkern::path_security::is_link_metadata;
use zip::read::ZipArchive;

type Result<T> = std::result::Result<T, String>;

/// Carpetas del gameDir que un import reemplaza por completo.
pub const REPLACE_FOLDERS: [&str; 5] = ["mods", "resourcepacks", "shaderpacks", "config", "saves"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferFormat {
    Legacy,
    Mrpack,
    CurseForge,
}

impl TransferFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Mrpack => "mrpack",
            Self::CurseForge => "curseforge",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Detected {
    pub format: TransferFormat,
    pub name: String,
    pub version: String,
    pub mc_version: Option<String>,
    pub loader: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferPreview {
    pub format: String,
    pub name: String,
    pub version: String,
    pub mc_version: Option<String>,
    pub loader: Option<String>,
    pub container_version: String,
    pub mismatch: bool,
    pub has_existing: bool,
    pub existing_files: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferResult {
    pub adopted: usize,
    pub warnings: Vec<String>,
}

/// Detecta el formato de un ZIP/modpack leyendo solo sus manifiestos.
pub fn detect(path: &Path) -> Result<Detected> {
    let file = File::open(path).map_err(|e| format!("No se pudo abrir el archivo: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("No es un archivo ZIP válido: {e}"))?;
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|n| n.ok().as_deref().map(str::to_owned))
        .collect();
    let has = |needle: &str| names.iter().any(|n| n == needle);

    if has("modrinth.index.json") {
        let meta =
            cubrinth::mrpack::parse_mrpack(path).map_err(|e| format!("Modpack inválido: {e}"))?;
        let (mc, loader) = match &meta.game_version {
            Some(gv) => (
                Some(gv.mc_version.clone()),
                Some(gv.loader.name().to_string()),
            ),
            None => (None, None),
        };
        return Ok(Detected {
            format: TransferFormat::Mrpack,
            name: meta.name,
            version: meta.version_id,
            mc_version: mc,
            loader,
        });
    }
    if has("manifest.json") {
        let meta = crate::services::curseforge_modpack::parse_curseforge_modpack(path)
            .map_err(|e| format!("Modpack inválido: {e}"))?;
        let (mc, loader) = match &meta.game_version {
            Some(gv) => (
                Some(gv.mc_version.clone()),
                Some(gv.loader.name().to_string()),
            ),
            None => (None, None),
        };
        return Ok(Detected {
            format: TransferFormat::CurseForge,
            name: meta.name,
            version: meta.version,
            mc_version: mc,
            loader,
        });
    }
    let pack_info = names
        .iter()
        .find(|n| *n == "pack_info.json" || n.ends_with("/pack_info.json"))
        .cloned();
    if let Some(entry_name) = pack_info {
        let mut text = String::new();
        let mut entry_file = archive
            .by_name(&entry_name)
            .map_err(|e| format!("No se pudo leer pack_info.json: {e}"))?;
        entry_file
            .read_to_string(&mut text)
            .map_err(|e| format!("No se pudo leer pack_info.json: {e}"))?;
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("pack_info.json inválido: {e}"))?;
        let get = |k: &str| value.get(k).and_then(|v| v.as_str()).map(str::to_owned);
        let raw_mc = get("mcVersion").unwrap_or_default();
        let loader = get("loader").filter(|s| !s.is_empty());
        return Ok(Detected {
            format: TransferFormat::Legacy,
            name: get("name").unwrap_or_else(|| "Contenedor importado".into()),
            version: get("version").unwrap_or_default(),
            mc_version: parse_mc_version(&raw_mc).or(if raw_mc.is_empty() {
                None
            } else {
                Some(raw_mc)
            }),
            loader: loader.or_else(|| parse_loader_word(&get("mcVersion").unwrap_or_default())),
        });
    }
    Err(
        "Formato no reconocido: se esperaba un ZIP Legacy (pack_info.json), un .mrpack o un modpack de CurseForge"
            .into(),
    )
}

/// Extrae la versión de Minecraft de textos como «Forge 1.20.1» o «1.20.1-Forge».
pub fn parse_mc_version(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            let mut dots = 0;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                if bytes[i] == b'.' {
                    dots += 1;
                }
                i += 1;
            }
            if dots >= 1 {
                let candidate = &text[start..i];
                if candidate.split('.').all(|p| !p.is_empty()) {
                    return Some(candidate.to_string());
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

pub fn parse_loader_word(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    for word in ["neoforge", "forge", "fabric", "quilt", "optifine"] {
        if lower.contains(word) {
            return Some(word.into());
        }
    }
    None
}

/// Cuenta los archivos (recursivo) en las carpetas que un import reemplaza.
pub fn count_existing_files(game_dir: &Path) -> u64 {
    let mut total = 0u64;
    for name in REPLACE_FOLDERS {
        let root = game_dir.join(name);
        let Ok(meta) = std::fs::symlink_metadata(&root) else {
            continue;
        };
        if !meta.is_dir() || is_link_metadata(&meta) {
            continue;
        }
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(read) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in read.flatten() {
                let path = entry.path();
                let is_dir = std::fs::symlink_metadata(&path)
                    .map(|meta| meta.is_dir() && !is_link_metadata(&meta))
                    .unwrap_or(false);
                if is_dir {
                    stack.push(path);
                } else {
                    total += 1;
                }
            }
        }
    }
    total
}

/// Reemplazo transaccional de carpetas del gameDir: las actuales se mueven a
/// un respaldo temporal y se restauran si la operación se aborta.
pub struct FolderSwap {
    game_dir: PathBuf,
    backup: Option<tempfile::TempDir>,
    backed_up: Vec<&'static str>,
    placed: Vec<&'static str>,
}

impl FolderSwap {
    pub fn new(game_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(game_dir)
            .map_err(|e| format!("No se pudo preparar el gameDir: {e}"))?;
        let backup = tempfile::Builder::new()
            .prefix(".papi-transfer-")
            .tempdir_in(game_dir)
            .map_err(|e| format!("No se pudo crear el respaldo temporal: {e}"))?;
        Ok(Self {
            game_dir: game_dir.to_path_buf(),
            backup: Some(backup),
            backed_up: Vec::new(),
            placed: Vec::new(),
        })
    }

    fn backup_path(&self) -> &Path {
        self.backup.as_ref().expect("backup").path()
    }

    /// Mueve las carpetas actuales a respaldo. Valida antes de mover nada.
    pub fn clear(&mut self) -> Result<()> {
        for name in REPLACE_FOLDERS {
            let path = self.game_dir.join(name);
            match std::fs::symlink_metadata(&path) {
                Ok(meta) => {
                    if is_link_metadata(&meta) || !meta.is_dir() {
                        return Err(format!(
                            "{name} no es una carpeta normal en el contenedor; no se puede reemplazar"
                        ));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("No se pudo leer {name}: {e}")),
            }
        }
        // Materializar los nombres estáticos para el vec de respaldos.
        let backup_root = self.backup_path().to_path_buf();
        for name in REPLACE_FOLDERS {
            let path = self.game_dir.join(name);
            if path.exists() {
                std::fs::rename(&path, backup_root.join(name))
                    .map_err(|e| format!("No se pudo respaldar {name}: {e}"))?;
                self.backed_up.push(name);
            }
        }
        Ok(())
    }

    /// Coloca una carpeta en el gameDir. Solo la mueve si está dentro de
    /// `staging`, la extracción propia; desde cualquier otro sitio la copia.
    pub fn place(&mut self, name: &'static str, source: &Path, staging: &Path) -> Result<()> {
        let dest = self.game_dir.join(name);
        // Se anota antes: una copia a medias también hay que retirarla.
        self.placed.push(name);
        if !(is_inside(source, staging) && std::fs::rename(source, &dest).is_ok()) {
            copy_tree(source, &dest)?;
        }
        Ok(())
    }

    /// Asegura en disco lo colocado, antes de que `commit` borre el respaldo.
    pub fn sync_placed(&self) -> Result<()> {
        for name in &self.placed {
            sync_tree(&self.game_dir.join(name))
                .map_err(|e| format!("No se pudo sincronizar {name}: {e}"))?;
        }
        // No todos los sistemas permiten sincronizar carpetas.
        let _ = File::open(&self.game_dir).and_then(|dir| dir.sync_all());
        Ok(())
    }

    fn restore(&mut self) -> Result<()> {
        let Some(backup) = self.backup.take() else {
            return Ok(());
        };
        for name in self.placed.drain(..) {
            let _ = std::fs::remove_dir_all(self.game_dir.join(name));
        }
        let mut failed = Vec::new();
        for name in self.backed_up.drain(..) {
            if let Err(e) = std::fs::rename(backup.path().join(name), self.game_dir.join(name)) {
                failed.push(format!("{name}: {e}"));
            }
        }
        if failed.is_empty() {
            return Ok(());
        }
        // Borrar el respaldo perdería los originales que no se pudieron reponer.
        Err(format!(
            "No se pudo restaurar {}. Los archivos originales siguen en {:?}",
            failed.join(", "),
            backup.keep()
        ))
    }

    pub fn rollback(mut self) -> Result<()> {
        let result = self.restore();
        if let Err(e) = &result {
            tracing::error!("{e}");
        }
        result
    }

    pub fn commit(mut self) -> Result<()> {
        self.backup = None;
        self.backed_up.clear();
        self.placed.clear();
        Ok(())
    }
}

/// Un intercambio sin confirmar se deshace: un error con `?` o un panic no
/// pueden llevarse el respaldo, que es lo único que queda del contenido.
impl Drop for FolderSwap {
    fn drop(&mut self) {
        if let Err(e) = self.restore() {
            tracing::error!("{e}");
        }
    }
}

/// `path` está dentro de `root` una vez resueltos los enlaces.
pub(crate) fn is_inside(path: &Path, root: &Path) -> bool {
    match (path.canonicalize(), root.canonicalize()) {
        (Ok(path), Ok(root)) => path != root && path.starts_with(root),
        _ => false,
    }
}

fn sync_tree(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            sync_tree(&entry.path())?;
        } else if kind.is_file() {
            // Windows exige acceso de escritura para sincronizar.
            std::fs::OpenOptions::new()
                .write(true)
                .open(entry.path())?
                .sync_all()?;
        }
    }
    let _ = File::open(dir).and_then(|dir| dir.sync_all());
    Ok(())
}

fn copy_tree(source: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest).map_err(|e| format!("No se pudo crear {:?}: {e}", dest))?;
    for entry in std::fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        let meta = std::fs::symlink_metadata(&from)
            .map_err(|e| format!("No se pudo leer {:?}: {e}", from))?;
        if meta.is_dir() && !is_link_metadata(&meta) {
            copy_tree(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| format!("No se pudo copiar {:?}: {e}", from))?;
        }
    }
    Ok(())
}

pub struct AdoptOutcome {
    pub entries: Vec<ContainerContentEntry>,
    pub warnings: Vec<String>,
}

/// Lee de `content.json` (formato Legacy) los archivos planos marcados
/// deshabilitados. Devuelve claves `carpeta/nombre` (p. ej. `mods/x.jar`).
pub fn read_legacy_disabled(payload: &Path) -> HashSet<String> {
    let mut disabled = HashSet::new();
    let Ok(text) = std::fs::read_to_string(payload.join("content.json")) else {
        return disabled;
    };
    let Ok(entries) = serde_json::from_str::<Vec<serde_json::Value>>(&text) else {
        return disabled;
    };
    for entry in &entries {
        if entry.get("enabled").and_then(|v| v.as_bool()) != Some(false) {
            continue;
        }
        let Some(kind) = entry.get("type").and_then(|v| v.as_str()) else {
            continue;
        };
        let dir = match kind {
            "mod" => "mods",
            "resourcepack" => "resourcepacks",
            "shaderpack" => "shaderpacks",
            _ => continue,
        };
        let Some(file_name) = entry.get("fileName").and_then(|v| v.as_str()) else {
            continue;
        };
        if let Some(name) = Path::new(file_name).file_name() {
            disabled.insert(format!("{dir}/{}", name.to_string_lossy()));
        }
    }
    disabled
}

/// Adopta los archivos planos de mods/resourcepacks/shaderpacks al almacén
/// global y devuelve las entradas del manifiesto. Los mundos quedan sueltos.
pub fn adopt_flat_content_with_storage(
    game_dir: &Path,
    version: &str,
    root: &Path,
    storage: ContentStorage,
) -> (Vec<ContainerContentEntry>, Vec<String>) {
    adopt_flat_content_with_disabled_and_storage(game_dir, version, root, &HashSet::new(), storage)
}

/// Como `adopt_flat_content`, pero además respeta los deshabilitados que
/// indica un `content.json` Legacy aunque el archivo no tenga `.disabled`.
#[cfg(test)]
pub fn adopt_flat_content_with_disabled(
    game_dir: &Path,
    version: &str,
    root: &Path,
    content_disabled: &HashSet<String>,
) -> (Vec<ContainerContentEntry>, Vec<String>) {
    adopt_flat_content_with_disabled_and_storage(
        game_dir,
        version,
        root,
        content_disabled,
        ContentStorage::Global,
    )
}

pub fn adopt_flat_content_with_disabled_and_storage(
    game_dir: &Path,
    version: &str,
    root: &Path,
    content_disabled: &HashSet<String>,
    storage: ContentStorage,
) -> (Vec<ContainerContentEntry>, Vec<String>) {
    adopt_flat_inner(
        game_dir,
        version,
        root,
        content_disabled,
        None,
        storage,
        &|_, _| {},
    )
}

/// Como `adopt_flat_content`, pero solo adopta archivos cuyas claves
/// `carpeta/nombre` (carpeta lógica) están en `pack_files`, sin importar mayúsculas.
pub fn adopt_pack_files_with_progress(
    game_dir: &Path,
    version: &str,
    root: &Path,
    storage: ContentStorage,
    pack_files: &BTreeSet<String>,
    progress: &(dyn Fn(usize, usize) + Send + Sync),
) -> (Vec<ContainerContentEntry>, Vec<String>) {
    let allowed: HashSet<String> = pack_files.iter().map(|p| p.to_lowercase()).collect();
    adopt_flat_inner(
        game_dir,
        version,
        root,
        &HashSet::new(),
        Some(&allowed),
        storage,
        progress,
    )
}

fn adopt_flat_inner(
    game_dir: &Path,
    version: &str,
    root: &Path,
    content_disabled: &HashSet<String>,
    allowed: Option<&HashSet<String>>,
    storage: ContentStorage,
    progress: &(dyn Fn(usize, usize) + Send + Sync),
) -> (Vec<ContainerContentEntry>, Vec<String>) {
    struct Candidate {
        kind: ContentKind,
        folder: PathBuf,
        path: PathBuf,
        raw_name: String,
        file_name: String,
        disabled: bool,
        suffixed_disabled: bool,
    }
    let mut warnings = Vec::new();
    let mut candidates = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (kind, dir) in [
        (ContentKind::Mod, "mods"),
        (ContentKind::ResourcePack, "resourcepacks"),
        (ContentKind::ShaderPack, "shaderpacks"),
    ] {
        let folder = game_dir.join(crate::services::pack_dir::physical_pack_dir(version, dir));
        let Ok(read) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut children: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
        children.sort();
        for path in children {
            let is_file = std::fs::metadata(&path)
                .map(|m| m.is_file())
                .unwrap_or(false);
            if !is_file {
                continue;
            }
            let raw_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (file_name, suffixed_disabled) = match raw_name.strip_suffix(".disabled") {
                Some(stripped) => (stripped.to_string(), true),
                None => (raw_name.clone(), false),
            };
            let disabled =
                suffixed_disabled || content_disabled.contains(&format!("{dir}/{file_name}"));
            if let Some(allowed) = allowed
                && !allowed.contains(&format!("{dir}/{file_name}").to_lowercase())
            {
                continue;
            }
            if !seen.insert(format!("{dir}/{file_name}")) {
                warnings.push(format!("{file_name}: ya existe en el contenedor importado"));
                continue;
            }
            candidates.push(Candidate {
                kind,
                folder: folder.clone(),
                path,
                raw_name,
                file_name,
                disabled,
                suffixed_disabled,
            });
        }
    }
    let total = candidates.len();
    progress(0, total);
    let mut entries = Vec::new();
    for (index, candidate) in candidates.into_iter().enumerate() {
        let Candidate {
            kind,
            folder,
            path,
            raw_name,
            file_name,
            disabled,
            suffixed_disabled,
        } = candidate;
        let source = if suffixed_disabled {
            let renamed = folder.join(&file_name);
            if renamed.exists() {
                warnings.push(format!(
                    "{raw_name}: ya existe {} sin desactivar; se deja suelto",
                    file_name
                ));
                None
            } else if let Err(e) = std::fs::rename(&path, &renamed) {
                warnings.push(format!("{raw_name}: no se pudo preparar: {e}"));
                None
            } else {
                Some(renamed)
            }
        } else {
            Some(path.clone())
        };
        if let Some(source) = source {
            match store::add_entry_with_storage(
                game_dir,
                version,
                root,
                &source,
                kind,
                file_name.clone(),
                storage,
                LinkMode::Native,
            ) {
                Ok(mut entry) => {
                    entry.enabled = !disabled;
                    entries.push(entry);
                }
                Err(e) => {
                    if suffixed_disabled {
                        let _ = std::fs::rename(&source, &path);
                    }
                    warnings.push(format!("{file_name}: {e}"));
                }
            }
        }
        progress(index + 1, total);
    }
    (entries, warnings)
}

/// Importa un ZIP Legacy: extrae a un staging dentro del gameDir, reemplaza
/// las carpetas y adopta el contenido plano. El contenido anterior se conserva
/// hasta que quien llama haga `commit`; ante cualquier error se restaura.
pub fn import_legacy_zip(
    zip_path: &Path,
    game_dir: &Path,
    version: &str,
    root: &Path,
) -> Result<(AdoptOutcome, FolderSwap)> {
    std::fs::create_dir_all(game_dir)
        .map_err(|e| format!("No se pudo preparar el gameDir: {e}"))?;
    let staging = tempfile::Builder::new()
        .prefix(".papi-import-")
        .tempdir_in(game_dir)
        .map_err(|e| format!("No se pudo crear el área temporal: {e}"))?;
    let payload = {
        let file = File::open(zip_path).map_err(|e| format!("No se pudo abrir el ZIP: {e}"))?;
        let mut archive =
            ZipArchive::new(file).map_err(|e| format!("No es un archivo ZIP válido: {e}"))?;
        // Sin fsync por archivo: se sincroniza una vez, antes de confirmar.
        zellkern::path_security::extract_zip_staging(&mut archive, staging.path(), &mut |_, _| {})
            .map_err(|e| format!("No se pudo extraer el ZIP: {e}"))?;
        resolve_payload_root(staging.path())
    };
    let content_disabled = read_legacy_disabled(&payload);

    let mut swap = FolderSwap::new(game_dir)?;
    swap.clear()?;
    for name in REPLACE_FOLDERS {
        let source = payload.join(name);
        if source.is_dir() {
            swap.place(name, &source, staging.path())?;
        }
    }
    let (entries, warnings) = adopt_flat_content_with_disabled_and_storage(
        game_dir,
        version,
        root,
        &content_disabled,
        ContentStorage::Exclusive,
    );
    swap.sync_placed()?;
    Ok((AdoptOutcome { entries, warnings }, swap))
}

pub fn resolve_payload_root(staging: &Path) -> PathBuf {
    if staging.join("pack_info.json").is_file()
        || staging.join("mods").is_dir()
        || staging.join("config").is_dir()
        || staging.join("saves").is_dir()
    {
        return staging.to_path_buf();
    }
    if let Ok(read) = std::fs::read_dir(staging) {
        let folders: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        if folders.len() == 1
            && (folders[0].join("pack_info.json").is_file()
                || folders[0].join("mods").is_dir()
                || folders[0].join("config").is_dir()
                || folders[0].join("saves").is_dir())
        {
            return folders[0].clone();
        }
    }
    let dot = staging.join(".minecraft");
    if dot.is_dir() {
        return dot;
    }
    staging.to_path_buf()
}

// ─────────────────────────────────────────────────────────────────────────────
// Exportación ZIP Legacy
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Serialize)]
struct LegacyEntry {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(rename = "sourcePath")]
    source_path: String,
    #[serde(rename = "fileName")]
    file_name: String,
    #[serde(rename = "addedAt")]
    added_at: String,
    enabled: bool,
}

pub struct LegacyExportInput {
    pub game_dir: PathBuf,
    pub manifest: Vec<ContainerContentEntry>,
    pub root: PathBuf,
    pub name: String,
    pub instance_version_id: String,
    pub dest: PathBuf,
}

fn is_regular_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

fn kind_dir(kind: ContentKind) -> Option<&'static str> {
    kind.dir_name()
}

fn kind_type(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::Mod => "mod",
        ContentKind::ResourcePack => "resourcepack",
        ContentKind::ShaderPack => "shaderpack",
        ContentKind::World => "world",
        ContentKind::Unknown => "unknown",
    }
}

fn collect_files_recursive(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            let is_dir = std::fs::symlink_metadata(&path)
                .map(|meta| meta.is_dir() && !is_link_metadata(&meta))
                .unwrap_or(false);
            if is_dir {
                stack.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Escribe el ZIP Legacy y devuelve la ruta final.
pub fn write_legacy_zip(input: &LegacyExportInput) -> Result<PathBuf> {
    let dest = &input.dest;
    if !dest.is_absolute()
        || !dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        return Err("El destino debe ser una ruta absoluta a un archivo .zip".into());
    }
    let parent = dest
        .parent()
        .ok_or_else(|| "Destino inválido".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("No se pudo crear el directorio destino: {e}"))?;
    if dest.starts_with(&input.game_dir) {
        return Err("Guarda el ZIP fuera del directorio del contenedor".into());
    }

    let game_version = zellkern::GameVersion::from_version_id(&input.instance_version_id);
    let loader_lower = game_version.loader.name().to_ascii_lowercase();
    let loader_capitalized = {
        let mut chars = loader_lower.chars();
        match chars.next() {
            Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
            None => loader_lower.clone(),
        }
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    // (zip_path, source, content_entry)
    let mut files: Vec<(String, PathBuf, Option<LegacyEntry>)> = Vec::new();
    let mut written: HashSet<String> = HashSet::new();
    let push_file = |files: &mut Vec<(String, PathBuf, Option<LegacyEntry>)>,
                     written: &mut HashSet<String>,
                     zip_path: String,
                     source: PathBuf,
                     entry: Option<LegacyEntry>| {
        if written.insert(zip_path.clone()) {
            files.push((zip_path, source, entry));
        }
    };

    // Contenido gestionado: primero el archivo físico, luego el blob del store
    // (los deshabilitados no están desplegados en el gameDir).
    for entry in &input.manifest {
        let Some(dir) = kind_dir(entry.kind) else {
            continue;
        };
        if entry.kind == ContentKind::World {
            continue;
        }
        let physical = input.game_dir.join(dir).join(&entry.file_name);
        let physical_disabled = input
            .game_dir
            .join(dir)
            .join(format!("{}.disabled", entry.file_name));
        let blob = store::blob_path(&input.root, entry.kind, &entry.id, &entry.file_name).ok();
        let source = [Some(physical), Some(physical_disabled), blob]
            .into_iter()
            .flatten()
            .find(|p| is_regular_file(p));
        let Some(source) = source else {
            continue;
        };
        let content = LegacyEntry {
            kind: kind_type(entry.kind),
            source_path: logical_path(&input.game_dir, dir, &entry.file_name),
            file_name: entry.file_name.clone(),
            added_at: iso8601(entry.added_at),
            enabled: entry.enabled,
        };
        push_file(
            &mut files,
            &mut written,
            format!("{dir}/{}", entry.file_name),
            source,
            Some(content),
        );
    }

    // Archivos sueltos en las carpetas planas.
    for (kind, dir) in [
        (ContentKind::Mod, "mods"),
        (ContentKind::ResourcePack, "resourcepacks"),
        (ContentKind::ShaderPack, "shaderpacks"),
    ] {
        let folder = input.game_dir.join(dir);
        let Ok(read) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut children: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
        children.sort();
        for path in children {
            if !is_regular_file(&path) {
                continue;
            }
            let raw = path.file_name().unwrap().to_string_lossy().into_owned();
            let (file_name, enabled) = match raw.strip_suffix(".disabled") {
                Some(stripped) => (stripped.to_string(), false),
                None => (raw.clone(), true),
            };
            let content = LegacyEntry {
                kind: kind_type(kind),
                source_path: logical_path(&input.game_dir, dir, &raw),
                file_name,
                added_at: iso8601(now),
                enabled,
            };
            push_file(
                &mut files,
                &mut written,
                format!("{dir}/{raw}"),
                path,
                Some(content),
            );
        }
    }

    // Mundos: carpetas físicas de saves/ + gestionados (activos, papelera o blob).
    let mut world_sources: Vec<(String, PathBuf, bool)> = Vec::new();
    let saves_dir = input.game_dir.join("saves");
    if let Ok(read) = std::fs::read_dir(&saves_dir) {
        let mut folders: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.join("level.dat").is_file())
            .collect();
        folders.sort();
        for folder in folders {
            let name = folder.file_name().unwrap().to_string_lossy().into_owned();
            let managed = input
                .manifest
                .iter()
                .find(|e| e.kind == ContentKind::World && e.file_name == name);
            let enabled = managed.map(|e| e.enabled).unwrap_or(true);
            world_sources.push((name, folder, enabled));
        }
    }
    for entry in &input.manifest {
        if entry.kind != ContentKind::World {
            continue;
        }
        if world_sources.iter().any(|(n, _, _)| n == &entry.file_name) {
            continue;
        }
        let stash = store::world_stash_path(&input.game_dir, &entry.file_name).ok();
        let blob =
            store::blob_path(&input.root, ContentKind::World, &entry.id, &entry.file_name).ok();
        let source = [stash, blob].into_iter().flatten().find(|p| p.is_dir());
        if let Some(source) = source {
            world_sources.push((entry.file_name.clone(), source, entry.enabled));
        }
    }
    for (world_name, world_dir, enabled) in &world_sources {
        for file in collect_files_recursive(world_dir) {
            let Ok(rel) = file.strip_prefix(world_dir) else {
                continue;
            };
            let rel_zip = rel.to_string_lossy().replace('\\', "/");
            let logical = format!("{}/saves/{world_name}/{rel_zip}", input.game_dir.display());
            let content = LegacyEntry {
                kind: "world",
                source_path: logical,
                file_name: file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                added_at: iso8601(now),
                enabled: *enabled,
            };
            push_file(
                &mut files,
                &mut written,
                format!("saves/{world_name}/{rel_zip}"),
                file,
                Some(content),
            );
        }
    }
    // Archivos sueltos en la raíz de saves/ (se copian tal cual, sin entrada).
    if let Ok(read) = std::fs::read_dir(&saves_dir) {
        let mut loose: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| is_regular_file(p))
            .collect();
        loose.sort();
        for path in loose {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            push_file(
                &mut files,
                &mut written,
                format!("saves/{name}"),
                path,
                None,
            );
        }
    }

    // Config completa.
    let config_dir = input.game_dir.join("config");
    if config_dir.is_dir() {
        for file in collect_files_recursive(&config_dir) {
            let Ok(rel) = file.strip_prefix(&config_dir) else {
                continue;
            };
            let rel_zip = rel.to_string_lossy().replace('\\', "/");
            push_file(
                &mut files,
                &mut written,
                format!("config/{rel_zip}"),
                file,
                None,
            );
        }
    }

    let content_entries: Vec<LegacyEntry> =
        files.iter().filter_map(|(_, _, e)| e.clone()).collect();
    let pack_info = serde_json::json!({
        "name": input.name,
        "version": "1.0",
        "mcVersion": format!("{}-{}", game_version.mc_version, loader_capitalized),
        "loader": loader_lower,
    });

    let mut temp = tempfile::Builder::new()
        .prefix(".papi-legacy-export-")
        .tempfile_in(parent)
        .map_err(|e| format!("No se pudo crear el archivo temporal: {e}"))?;
    {
        let mut zip = zip::ZipWriter::new(temp.as_file_mut());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        write_text(
            &mut zip,
            "pack_info.json",
            &serde_json::to_string_pretty(&pack_info).unwrap(),
            options,
        )?;
        write_text(
            &mut zip,
            "content.json",
            &serde_json::to_string_pretty(&content_entries).unwrap(),
            options,
        )?;
        let mut dirs_written: HashSet<String> = HashSet::new();
        for (zip_path, source, _) in &files {
            add_parent_dirs(&mut zip, zip_path, &mut dirs_written, options)?;
            let meta = std::fs::metadata(source)
                .map_err(|e| format!("No se pudo leer {:?}: {e}", source))?;
            zip.start_file(zip_path, options.large_file(meta.len() >= u32::MAX as u64))
                .map_err(|e| format!("No se pudo escribir {zip_path}: {e}"))?;
            let mut src =
                File::open(source).map_err(|e| format!("No se pudo abrir {:?}: {e}", source))?;
            std::io::copy(&mut src, &mut zip)
                .map_err(|e| format!("No se pudo escribir {zip_path}: {e}"))?;
        }
        zip.finish()
            .map_err(|e| format!("No se pudo finalizar el ZIP: {e}"))?;
    }
    temp.as_file()
        .sync_all()
        .map_err(|e| format!("No se pudo guardar el ZIP: {e}"))?;
    temp.persist(dest)
        .map_err(|e| format!("No se pudo guardar el ZIP: {e}"))?;
    Ok(dest.to_path_buf())
}

fn logical_path(game_dir: &Path, dir: &str, file_name: &str) -> String {
    format!("{}/{dir}/{file_name}", game_dir.display())
}

fn write_text<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    name: &str,
    text: &str,
    options: zip::write::SimpleFileOptions,
) -> Result<()> {
    zip.start_file(name, options)
        .map_err(|e| format!("No se pudo escribir {name}: {e}"))?;
    zip.write_all(text.as_bytes())
        .map_err(|e| format!("No se pudo escribir {name}: {e}"))?;
    Ok(())
}

fn add_parent_dirs<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    zip_path: &str,
    written: &mut HashSet<String>,
    options: zip::write::SimpleFileOptions,
) -> Result<()> {
    let mut current = String::new();
    let parts: Vec<&str> = zip_path.split('/').collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        if !current.is_empty() {
            current.push('/');
        }
        current.push_str(part);
        if written.insert(current.clone()) {
            zip.add_directory(format!("{current}/"), options)
                .map_err(|e| format!("No se pudo escribir la carpeta {current}: {e}"))?;
        }
    }
    Ok(())
}

/// Segundos desde epoch → fecha ISO-8601 UTC (sin dependencia de reloj).
fn iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let secs_of_day = secs % 86_400;
    let (h, m, s) = (
        secs_of_day / 3600,
        (secs_of_day % 3600) / 60,
        secs_of_day % 60,
    );
    // Algoritmo civil-from-days de Howard Hinnant.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if mo <= 2 { y + 1 } else { y };
    format!("{year:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_conocido() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn parsea_version_y_loader() {
        assert_eq!(parse_mc_version("Forge 1.20.1").as_deref(), Some("1.20.1"));
        assert_eq!(parse_mc_version("1.20.1-Forge").as_deref(), Some("1.20.1"));
        assert_eq!(parse_loader_word("1.20.1-Forge").as_deref(), Some("forge"));
        assert_eq!(parse_loader_word("1.21.1"), None);
    }

    #[test]
    fn swap_restaura_al_abortar() {
        let base = tempfile::tempdir().unwrap();
        let game = base.path().join("game");
        std::fs::create_dir_all(game.join("mods")).unwrap();
        std::fs::write(game.join("mods").join("viejo.jar"), b"viejo").unwrap();
        let mut swap = FolderSwap::new(&game).unwrap();
        swap.clear().unwrap();
        assert!(!game.join("mods").exists());
        swap.rollback().unwrap();
        assert_eq!(
            std::fs::read(game.join("mods").join("viejo.jar")).unwrap(),
            b"viejo"
        );
    }

    fn game_with_old_content(base: &Path) -> PathBuf {
        let game = base.join("game");
        std::fs::create_dir_all(game.join("mods")).unwrap();
        std::fs::create_dir_all(game.join("saves/Mundo")).unwrap();
        std::fs::write(game.join("mods/viejo.jar"), b"viejo").unwrap();
        std::fs::write(game.join("saves/Mundo/level.dat"), b"mundo").unwrap();
        game
    }

    fn assert_old_content(game: &Path) {
        assert_eq!(
            std::fs::read(game.join("mods/viejo.jar")).unwrap(),
            b"viejo"
        );
        assert_eq!(
            std::fs::read(game.join("saves/Mundo/level.dat")).unwrap(),
            b"mundo"
        );
        let mut names: Vec<_> = std::fs::read_dir(game)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["mods", "saves"], "no deben quedar temporales");
    }

    #[cfg(unix)]
    #[test]
    fn un_fallo_a_mitad_deja_el_contenedor_y_el_origen_como_estaban() {
        let base = tempfile::tempdir().unwrap();
        let game = game_with_old_content(base.path());
        let staging = base.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        // Carpeta del usuario (fuera del staging) con un enlace roto: la copia
        // falla después de haber escrito el primer archivo.
        let user = base.path().join("usuario");
        std::fs::create_dir_all(user.join("mods")).unwrap();
        std::fs::create_dir_all(user.join("config")).unwrap();
        std::fs::write(user.join("mods/nuevo.jar"), b"nuevo").unwrap();
        std::fs::write(user.join("config/a.toml"), b"a").unwrap();
        std::os::unix::fs::symlink(base.path().join("nada"), user.join("config/roto")).unwrap();

        {
            let mut swap = FolderSwap::new(&game).unwrap();
            swap.clear().unwrap();
            swap.place("mods", &user.join("mods"), &staging).unwrap();
            assert!(
                swap.place("config", &user.join("config"), &staging)
                    .is_err()
            );
            // Sin commit, como al salir por un `?`.
        }

        assert_old_content(&game);
        assert_eq!(
            std::fs::read(user.join("mods/nuevo.jar")).unwrap(),
            b"nuevo"
        );
        assert_eq!(std::fs::read(user.join("config/a.toml")).unwrap(), b"a");
    }

    #[test]
    fn desde_la_extraccion_propia_se_mueve() {
        let base = tempfile::tempdir().unwrap();
        let game = game_with_old_content(base.path());
        let staging = base.path().join("staging");
        std::fs::create_dir_all(staging.join("mods")).unwrap();
        std::fs::write(staging.join("mods/nuevo.jar"), b"nuevo").unwrap();
        let mut swap = FolderSwap::new(&game).unwrap();
        swap.clear().unwrap();
        swap.place("mods", &staging.join("mods"), &staging).unwrap();
        swap.sync_placed().unwrap();
        swap.commit().unwrap();
        assert!(!staging.join("mods").exists());
        assert!(game.join("mods/nuevo.jar").is_file());
    }

    #[test]
    fn un_zip_danado_no_toca_el_contenedor() {
        let base = tempfile::tempdir().unwrap();
        let game = game_with_old_content(base.path());
        let zip_path = base.path().join("malo.zip");
        {
            let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
            let stored = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            zip.start_file("mods/a.jar", stored).unwrap();
            zip.write_all(b"contenido-a").unwrap();
            zip.start_file("mods/b.jar", stored).unwrap();
            zip.write_all(b"contenido-b").unwrap();
            zip.finish().unwrap();
        }
        // Alterar la segunda entrada: el CRC falla tras extraer la primera.
        let mut bytes = std::fs::read(&zip_path).unwrap();
        let at = bytes.windows(11).position(|w| w == b"contenido-b").unwrap();
        bytes[at] = b'X';
        std::fs::write(&zip_path, bytes).unwrap();

        assert!(import_legacy_zip(&zip_path, &game, "1.20.1", &base.path().join("root")).is_err());
        assert_old_content(&game);
    }

    #[test]
    fn si_no_se_puede_restaurar_el_respaldo_se_conserva() {
        let base = tempfile::tempdir().unwrap();
        let game = game_with_old_content(base.path());
        let mut swap = FolderSwap::new(&game).unwrap();
        swap.clear().unwrap();
        // Algo ocupa el sitio de `mods` y no se puede reponer encima.
        std::fs::write(game.join("mods"), b"ocupado").unwrap();
        let backup = swap.backup_path().to_path_buf();
        assert!(swap.rollback().is_err());
        assert_eq!(
            std::fs::read(backup.join("mods/viejo.jar")).unwrap(),
            b"viejo"
        );
    }

    #[test]
    fn roundtrip_legacy_importa_y_exporta() {
        use std::io::Cursor;

        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("store");
        let game = base.path().join("game");
        std::fs::create_dir_all(game.join("mods")).unwrap();
        std::fs::write(game.join("mods").join("viejo.jar"), b"viejo").unwrap();

        // ZIP Legacy mínimo, con la forma del exportador anterior.
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default();
            let files: [(&str, &[u8]); 5] = [
                (
                    "pack_info.json",
                    br#"{"name":"mods verity","version":"1.0","mcVersion":"Forge 1.20.1","loader":"forge"}"#,
                ),
                ("mods/nuevo.jar", b"nuevo-mod"),
                ("mods/off.jar.disabled", b"off-mod"),
                ("config/x.toml", b"x=1"),
                ("saves/Mundo nuevo/level.dat", b"level"),
            ];
            for (name, content) in files {
                zip.start_file(name, options).unwrap();
                zip.write_all(content).unwrap();
            }
            zip.finish().unwrap();
        }
        let zip_path = base.path().join("legacy.zip");
        std::fs::write(&zip_path, buffer.into_inner()).unwrap();

        let detected = detect(&zip_path).unwrap();
        assert_eq!(detected.format, TransferFormat::Legacy);
        assert_eq!(detected.name, "mods verity");
        assert_eq!(detected.mc_version.as_deref(), Some("1.20.1"));
        assert_eq!(detected.loader.as_deref(), Some("forge"));

        let (outcome, swap) = import_legacy_zip(&zip_path, &game, "1.20.1-Forge", &root).unwrap();
        swap.commit().unwrap();
        assert!(!game.join("mods/viejo.jar").exists());
        assert!(game.join("mods/nuevo.jar").is_file());
        assert!(game.join("saves/Mundo nuevo/level.dat").is_file());
        assert_eq!(outcome.entries.len(), 2);
        let off = outcome
            .entries
            .iter()
            .find(|e| e.file_name == "off.jar")
            .unwrap();
        assert!(!off.enabled);
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);

        let dest = base.path().join("export.zip");
        let exported = write_legacy_zip(&LegacyExportInput {
            game_dir: game.clone(),
            manifest: outcome.entries,
            root,
            name: "roundtrip".into(),
            instance_version_id: "1.20.1-Forge".into(),
            dest,
        })
        .unwrap();
        let file = File::open(&exported).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let names: Vec<String> = archive
            .file_names()
            .filter_map(|n| n.ok().as_deref().map(str::to_owned))
            .collect();
        for expected in [
            "pack_info.json",
            "content.json",
            "mods/nuevo.jar",
            "mods/off.jar",
            "config/x.toml",
            "saves/Mundo nuevo/level.dat",
        ] {
            assert!(
                names.iter().any(|n| n == expected),
                "falta {expected} en {names:?}"
            );
        }
        let mut content_json = String::new();
        archive
            .by_name("content.json")
            .unwrap()
            .read_to_string(&mut content_json)
            .unwrap();
        let entries: Vec<serde_json::Value> = serde_json::from_str(&content_json).unwrap();
        let off_entry = entries
            .iter()
            .find(|e| e["fileName"] == "off.jar")
            .expect("off.jar en content.json");
        assert_eq!(off_entry["enabled"], false);
    }

    #[test]
    fn content_json_deshabilitado_se_respeta() {
        let base = tempfile::tempdir().unwrap();
        let payload = base.path().join("payload");
        let game = base.path().join("game");
        let root = base.path().join("store");
        std::fs::create_dir_all(payload.join("mods")).unwrap();
        std::fs::create_dir_all(game.join("mods")).unwrap();
        std::fs::write(game.join("mods").join("apagado.jar"), b"apagado").unwrap();
        std::fs::write(
            payload.join("content.json"),
            r#"[{"type":"mod","sourcePath":"x","fileName":"apagado.jar","addedAt":"2026-01-01T00:00:00Z","enabled":false},{"type":"mod","sourcePath":"x","fileName":"otro.jar","addedAt":"2026-01-01T00:00:00Z","enabled":true}]"#,
        )
        .unwrap();

        let disabled = read_legacy_disabled(&payload);
        assert!(disabled.contains("mods/apagado.jar"));
        assert!(!disabled.contains("mods/otro.jar"));

        let (entries, warnings) =
            adopt_flat_content_with_disabled(&game, "1.20.1-Forge", &root, &disabled);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file_name, "apagado.jar");
        assert!(!entries[0].enabled);
    }
}
