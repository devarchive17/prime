//! Lectura de los datos de CubicLauncher o de un launcher derivado.

use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};
use zellkern::GameVersion;

use super::code;
use super::copy::io_error;
use crate::services::instance_manager::DELETION_DIR;
use crate::services::options_profiles::BACKUP_DIR;
use crate::services::skin_closet_manager::SkinClosetData;

/// Se vuelven a generar solos.
pub(super) const REGENERABLE: [&str; 3] = ["cache", "logs", "crash-reports"];
const KNOWN: [&str; 6] = [
    "instances",
    "shared",
    "settings",
    "themes",
    "wallpapers",
    "skins",
];
const REGENERABLE_SETTINGS: [&str; 6] = [
    "i18n",
    "manifest.crep",
    "fabric.crep",
    "forge_v3.crep",
    "neoforge_v3.crep",
    "quilt.crep",
];
/// Prime los descarga cuando hacen falta.
const DOWNLOADABLE: [&str; 5] = ["versions", "libraries", "assets", "natives", "runtimes"];
/// Archivos que crea el sistema operativo al abrir una carpeta.
const SYSTEM_FILES: [&str; 3] = [".DS_Store", "desktop.ini", "Thumbs.db"];

pub(super) struct SourceInstance {
    pub folder: String,
    pub uuid: String,
    pub path: PathBuf,
}

pub(super) struct Source {
    pub root: PathBuf,
    pub instances_dir: PathBuf,
    pub shared_dir: PathBuf,
    /// Las instancias están en una carpeta elegida por el usuario.
    pub custom_instances: bool,
    pub settings: Map<String, Value>,
    pub settings_invalid: bool,
    pub instances: Vec<SourceInstance>,
    /// Carpetas con un `instance.cub` que no se puede leer.
    pub invalid: Vec<String>,
}

impl Source {
    /// `None` si la carpeta no tiene la estructura de CubicLauncher.
    pub fn open(folder: &Path, prime: &Path) -> Result<Option<Self>, String> {
        // La carpeta empieza por punto y los selectores suelen ocultarla:
        // también vale elegir la que la contiene.
        let nested = folder.join(".cubic");
        let root = if looks_like_data(folder) {
            folder.to_path_buf()
        } else if looks_like_data(&nested) {
            nested
        } else {
            return Ok(None);
        };
        if overlaps(&root, prime) {
            return Err(code("CUBIC_IMPORT_OWN_FOLDER"));
        }

        let file = root.join("settings").join("settings.cub");
        let parsed = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice::<Map<String, Value>>(&bytes).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Map::new()),
            Err(e) => return Err(io_error(&file, e)),
        };
        let settings_invalid = parsed.is_none();
        let settings = parsed.unwrap_or_default();
        let custom = |key: &str| {
            settings
                .get(key)
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let default_instances = root.join("instances");
        let instances_dir = custom("custom_instances_dir").unwrap_or(default_instances.clone());
        let shared_dir = custom("custom_shared_dir").unwrap_or(root.join("shared"));
        if overlaps(&instances_dir, prime) || overlaps(&shared_dir, prime) {
            return Err(code("CUBIC_IMPORT_OWN_FOLDER"));
        }

        let mut source = Self {
            custom_instances: instances_dir != default_instances,
            root,
            instances_dir,
            shared_dir,
            settings,
            settings_invalid,
            instances: Vec::new(),
            invalid: Vec::new(),
        };
        source.read_instances()?;
        Ok(Some(source))
    }

    fn read_instances(&mut self) -> Result<(), String> {
        let entries = match fs::read_dir(&self.instances_dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io_error(&self.instances_dir, e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| io_error(&self.instances_dir, e))?;
            let path = entry.path();
            let folder = entry.file_name().to_string_lossy().into_owned();
            if folder.starts_with('.') || !path.is_dir() {
                continue;
            }
            match read_instance(&path) {
                Some(value) if value["name"] == folder.as_str() => {
                    self.instances.push(SourceInstance {
                        uuid: value["uuid"].as_str().unwrap_or_default().to_string(),
                        folder,
                        path,
                    });
                }
                _ if path.join("instance.cub").exists() => self.invalid.push(folder),
                _ => {}
            }
        }
        self.instances
            .sort_by_key(|instance| instance.folder.to_lowercase());
        self.invalid.sort();
        Ok(())
    }

    pub fn users(&self) -> &[Value] {
        self.settings
            .get("user")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn themes(&self) -> Vec<String> {
        let mut themes: Vec<_> = subdirectories(&self.root.join("themes")).collect();
        themes.sort();
        themes
    }

    pub fn closet(&self) -> Option<SkinClosetData> {
        let bytes = fs::read(self.root.join("settings").join("skin_closet.json")).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Motivo por el que la carpeta no puede ir a la papelera aunque se haya
    /// copiado todo.
    pub fn undeletable(&self) -> Option<&'static str> {
        let root = &self.root;
        if fs::symlink_metadata(root).map_or(true, |meta| meta.file_type().is_symlink()) {
            return Some("linkedFolder");
        }
        let custom_inside = (self.custom_instances && contains(root, &self.instances_dir))
            || (self.custom_shared() && contains(root, &self.shared_dir));
        custom_inside.then_some("customFolder")
    }

    fn custom_shared(&self) -> bool {
        self.shared_dir != self.root.join("shared")
    }

    /// Carpetas con archivos que Prime no sabe usar y su ruta dentro del archivo.
    pub fn unknown(&self) -> Vec<(PathBuf, PathBuf, HashSet<String>)> {
        let root = &self.root;
        let shared = root.join("shared");
        let instances = root.join("instances");
        let custom = [&self.instances_dir, &self.shared_dir];
        let is_instance = |name: &str| {
            !self.custom_instances
                && self
                    .instances
                    .iter()
                    .any(|instance| instance.folder == name)
        };
        let folders = [
            (
                root.clone(),
                PathBuf::new(),
                names(root, |name| {
                    !KNOWN.contains(&name)
                        && !REGENERABLE.contains(&name)
                        && !custom.iter().any(|dir| dir.starts_with(root.join(name)))
                }),
            ),
            (
                root.join("settings"),
                "settings".into(),
                names(&root.join("settings"), |name| {
                    !REGENERABLE_SETTINGS.contains(&name) && name != BACKUP_DIR
                }),
            ),
            (
                instances.clone(),
                "instances".into(),
                names(&instances, |name| {
                    name != DELETION_DIR && !is_instance(name)
                }),
            ),
            (
                shared.clone(),
                "shared".into(),
                names(&shared, |name| {
                    !DOWNLOADABLE.contains(&name) && (self.custom_shared() || name != "content")
                }),
            ),
            (
                self.shared_dir.join("versions"),
                "shared/versions".into(),
                names(&self.shared_dir.join("versions"), |name| {
                    !is_downloadable(&self.shared_dir.join("versions").join(name), name)
                }),
            ),
        ];
        folders
            .into_iter()
            .filter(|(_, _, names)| !names.is_empty())
            .collect()
    }

    /// CubicLauncher, una versión anterior de Prime o un Minecraft suyo abierto.
    pub fn in_use(&self) -> bool {
        let system = System::new_with_specifics(
            RefreshKind::new()
                .with_processes(ProcessRefreshKind::new().with_cmd(UpdateKind::Always)),
        );
        let own = sysinfo::get_current_pid().ok();
        // El supervisor de crashes es este mismo programa en otro proceso.
        let supervisor = own
            .and_then(|pid| system.process(pid))
            .and_then(|process| process.parent());
        let folders = [&self.root, &self.instances_dir].map(|path| path.display().to_string());
        system.processes().values().any(|process| {
            let pid = Some(process.pid());
            if pid == own
                || pid == supervisor
                || process.parent() == own
                || process.thread_kind().is_some()
            {
                return false;
            }
            let name = process.name().to_lowercase();
            // Linux recorta los nombres de proceso a 15 caracteres.
            name.starts_with("cubiclauncher")
                || name.starts_with("papilauncherpri")
                || (name.starts_with("java")
                    && process
                        .cmd()
                        .iter()
                        .any(|arg| folders.iter().any(|folder| arg.contains(folder))))
        })
    }
}

/// Lee `instance.cub` como JSON para no perder los campos que Prime no conoce.
pub(super) fn read_instance(dir: &Path) -> Option<Value> {
    let value: Value = serde_json::from_slice(&fs::read(dir.join("instance.cub")).ok()?).ok()?;
    let uuid = value.get("uuid")?.as_str()?;
    uuid::Uuid::parse_str(uuid).ok()?;
    zellkern::path_security::validate_version(value.get("version")?.as_str()?).ok()?;
    Some(value)
}

fn looks_like_data(folder: &Path) -> bool {
    folder.join("settings").join("settings.cub").is_file()
        || subdirectories(&folder.join("instances")).any(|name| {
            folder
                .join("instances")
                .join(name)
                .join("instance.cub")
                .is_file()
        })
}

fn subdirectories(dir: &Path) -> impl Iterator<Item = String> + use<> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
}

fn names(dir: &Path, keep: impl Fn(&str) -> bool) -> HashSet<String> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !SYSTEM_FILES.contains(&name.as_str()) && keep(name))
        .collect()
}

/// Versiones de Mojang o con el nombre que les da el launcher a los loaders.
/// Las que añadió el usuario a mano no se podrían recuperar.
fn is_downloadable(dir: &Path, id: &str) -> bool {
    let version = GameVersion::from_version_id(id);
    if !version.loader.is_vanilla() {
        return version.to_version_id() == id;
    }
    fs::read(dir.join(format!("{id}.json")))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|json| Some(json.pointer("/downloads/client/url")?.as_str()?.to_owned()))
        .and_then(|url| url::Url::parse(&url).ok())
        .and_then(|url| url.host_str().map(|host| host.ends_with(".mojang.com")))
        .unwrap_or(false)
}

fn contains(parent: &Path, child: &Path) -> bool {
    let resolve = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    resolve(child).starts_with(resolve(parent))
}

fn overlaps(a: &Path, b: &Path) -> bool {
    contains(a, b) || contains(b, a)
}
