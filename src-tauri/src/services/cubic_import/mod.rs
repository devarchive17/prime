//! Importa los datos de CubicLauncher o de un launcher derivado copiándolos.
//! Solo se copia lo que no se puede volver a descargar. El origen no se
//! modifica; si se pide, al final se envía a la papelera del sistema.

mod copy;
mod settings;
mod source;
mod trash;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::ipc::Channel;

use crate::core::{AppEvent, PathManager, emit, json_error};
use crate::services::instance_manager::{InstanceData, MAX_LEN, validate_instance_name};
use crate::services::modpack_update::JOURNAL_DIR;
use crate::services::options_profiles::{self, BACKUP_DIR};
use crate::services::skin_closet_manager::SkinClosetManager;
use crate::services::{InstanceManager, SettingsManager, shared_storage, storage_migration};
use copy::{Control, Links, Tree, fingerprint, io_error, same_content};
use settings::{PathMap, merge_accounts, merge_closet, merge_settings};
use source::{REGENERABLE, Source, SourceInstance, read_instance};

const REGISTRY: &str = "cubic-import.json";
const ARCHIVE: &str = "archivos-cubiclauncher";
const STAGING_PREFIX: &str = ".papi-import-";
/// Margen para que la copia no deje el disco completamente lleno.
const SPACE_MARGIN: u64 = 256 * 1024 * 1024;

static CANCELLED: AtomicBool = AtomicBool::new(false);

fn code(code: &str) -> String {
    json_error(code, &[])
}

#[derive(Clone, Copy, Deserialize)]
pub struct Selection {
    pub instances: bool,
    pub settings: bool,
    pub accounts: bool,
    pub skins: bool,
    pub themes: bool,
    pub others: bool,
}

impl Selection {
    fn is_complete(self) -> bool {
        self.instances && self.settings && self.accounts && self.skins && self.themes && self.others
    }
}

#[derive(Serialize)]
pub struct Detection {
    pub root: PathBuf,
    pub instances: Vec<String>,
    pub settings: bool,
    pub accounts: Vec<String>,
    pub skins: usize,
    pub themes: Vec<String>,
    pub others: bool,
    /// Todavía no se ha importado todo: hay que ofrecerlo al iniciar.
    pub pending: bool,
}

#[derive(Clone, Default, Serialize)]
pub struct Progress {
    pub phase: &'static str,
    pub item: String,
    pub copied: u64,
    pub total: u64,
}

#[derive(Debug, Serialize)]
pub struct Issue {
    pub item: String,
    pub error: String,
}

impl Issue {
    fn new(item: impl Into<String>, error: String) -> Self {
        Self {
            item: item.into(),
            error,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TrashResult {
    pub moved: bool,
    /// Por qué se conservó la carpeta.
    pub reason: Option<&'static str>,
    pub detail: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub instances: Vec<String>,
    pub accounts: usize,
    /// Instancias copiadas en una importación anterior y sin cambios desde entonces.
    pub unchanged: usize,
    pub issues: Vec<Issue>,
    pub cancelled: bool,
    /// Carpeta con los archivos que Prime no usa.
    pub archive: Option<PathBuf>,
    /// `None` si no se pidió.
    pub trash: Option<TrashResult>,
}

/// Lo importado hasta ahora, para poder repetir sin duplicar ni volver a preguntar.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Registry {
    /// Huella del original de cada instancia copiada, por UUID.
    instances: BTreeMap<String, String>,
    completed: BTreeSet<PathBuf>,
}

impl Registry {
    fn load(target: &Target) -> Self {
        fs::read(target.registry())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, target: &Target) -> Result<(), String> {
        let path = target.registry();
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        fs::create_dir_all(target.data.join("settings")).map_err(|e| io_error(&path, e))?;
        crate::core::atomic_file::write(&path, &bytes).map_err(|e| io_error(&path, e))
    }
}

/// Carpetas de Prime.
struct Target {
    data: PathBuf,
    instances: PathBuf,
    shared: PathBuf,
}

impl Target {
    fn current() -> Result<Self, String> {
        let paths = PathManager::get();
        let data = paths
            .get_settings_dir()
            .parent()
            .ok_or_else(|| code("CUBIC_IMPORT_OWN_FOLDER"))?;
        Ok(Self {
            data: data.to_path_buf(),
            instances: paths.get_instance_dir(),
            shared: paths.get_shared_dir(),
        })
    }

    fn registry(&self) -> PathBuf {
        self.data.join("settings").join(REGISTRY)
    }

    fn archive(&self) -> PathBuf {
        self.data.join(ARCHIVE)
    }
}

/// Resultado de copiar los archivos, antes de fusionar ajustes y cuentas.
#[derive(Default)]
struct Copied {
    report: Report,
    paths: PathMap,
    /// Id de cada tema de origen y el que tiene en Prime.
    themes: HashMap<String, String>,
    /// Alguna instancia de una carpeta personalizada enlaza a archivos de la
    /// carpeta de CubicLauncher y dejaría de funcionar allí sin ella.
    linked: bool,
}

pub async fn detect(root: Option<PathBuf>) -> Result<Option<Detection>, String> {
    tokio::task::spawn_blocking(move || {
        let target = Target::current()?;
        let root = root.unwrap_or_else(crate::core::cubiclauncher_dir);
        Ok(Source::open(&root, &target.data)?.map(|source| describe(&source, &target)))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn describe(source: &Source, target: &Target) -> Detection {
    Detection {
        instances: source.instances.iter().map(|i| i.folder.clone()).collect(),
        settings: !source.settings.is_empty(),
        accounts: source
            .users()
            .iter()
            .filter_map(|user| Some(user["username"].as_str()?.to_string()))
            .collect(),
        skins: source
            .closet()
            .map_or(0, |closet| closet.entries.values().map(Vec::len).sum()),
        themes: source.themes(),
        others: !source.unknown().is_empty(),
        pending: !Registry::load(target).completed.contains(&source.root),
        root: source.root.clone(),
    }
}

pub fn cancel() {
    CANCELLED.store(true, Ordering::Relaxed);
}

/// La tarea sigue aunque la ventana se recargue: interrumpirla entre la copia y
/// el registro dejaría instancias sin mostrar hasta el siguiente inicio.
pub async fn import(
    root: Option<PathBuf>,
    selection: Selection,
    trash_original: bool,
    on_progress: Channel<Progress>,
) -> Result<Report, String> {
    tokio::spawn(run(root, selection, trash_original, on_progress))
        .await
        .map_err(|e| e.to_string())?
}

async fn run(
    root: Option<PathBuf>,
    selection: Selection,
    trash_original: bool,
    on_progress: Channel<Progress>,
) -> Result<Report, String> {
    // También impide cambiar la carpeta de instancias durante la copia.
    let _storage = storage_migration::reserve().ok_or_else(|| code("CUBIC_IMPORT_BUSY"))?;
    let shared = shared_storage::acquire().await;
    CANCELLED.store(false, Ordering::Relaxed);

    let (source, before, mut copied) = tokio::task::spawn_blocking({
        let on_progress = on_progress.clone();
        move || {
            let _shared = shared;
            let target = Target::current()?;
            let root = root.unwrap_or_else(crate::core::cubiclauncher_dir);
            let source =
                Source::open(&root, &target.data)?.ok_or_else(|| code("CUBIC_IMPORT_NOT_FOUND"))?;
            if source.in_use() {
                return Err(code("CUBIC_IMPORT_IN_USE"));
            }
            let send = |progress: &Progress| {
                let _ = on_progress.send(progress.clone());
            };
            let mut control = Control::new(&CANCELLED, &send);
            control.phase("checking", "");
            let before = root_fingerprint(&source);
            let copied = copy_files(&source, &target, selection, &disks(), &mut control)?;
            Ok::<_, String>((source, before, copied))
        }
    })
    .await
    .map_err(|e| e.to_string())??;

    let _ = on_progress.send(Progress {
        phase: "finishing",
        ..Progress::default()
    });
    let manager = InstanceManager::get();
    for name in &copied.report.instances {
        if let Some(handle) = manager.adopt(name).await {
            emit(AppEvent::InstanceCreated {
                id: handle.uuid.to_string().into(),
                dto: handle.to_dto().await,
            });
        }
    }
    if copied.report.cancelled {
        return Ok(copied.report);
    }

    if selection.skins
        && let Some(closet) = source.closet()
    {
        SkinClosetManager::update(|current| merge_closet(current, closet, &copied.paths)).await?;
    }
    let (source, mut copied) = tokio::task::spawn_blocking(move || {
        merge_state(&source, selection, &mut copied);
        (source, copied)
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Err(error) = SettingsManager::save().await {
        let error = error.to_json();
        copied.report.issues.push(Issue::new("settings.cub", error));
    }

    let _ = on_progress.send(Progress {
        phase: "trashing",
        ..Progress::default()
    });
    tokio::task::spawn_blocking(move || {
        let target = Target::current()?;
        let (mut report, linked) = (copied.report, copied.linked);
        if trash_original {
            report.trash = Some(discard(
                &source,
                before.as_deref(),
                selection,
                &report,
                linked,
                trash::move_to_trash,
            ));
        }
        finish(&source, &target, selection, &report)?;
        Ok(report)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn merge_state(source: &Source, selection: Selection, copied: &mut Copied) {
    let issues = &mut copied.report.issues;
    if selection.settings {
        let path = source.root.join("settings").join("options_profiles.cub");
        if path.is_file()
            && let Err(error) = options_profiles::import(&path)
        {
            issues.push(Issue::new("options_profiles.cub", error.to_json()));
        }
    }
    if !selection.settings && !selection.accounts {
        return;
    }
    let mut added = 0;
    let result = SettingsManager::write(|current| {
        if selection.settings {
            merge_settings(current, source, &copied.paths, &copied.themes);
        }
        if selection.accounts {
            let import_tokens = |uuid: &str| {
                launchwerk::auth::storage::SecureStorage::import_from_cubiclauncher(uuid)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            };
            added = merge_accounts(current, source, &copied.paths, import_tokens, issues);
        }
    });
    if let Err(error) = result {
        issues.push(Issue::new("settings.cub", error.to_string()));
    }
    copied.report.accounts = added;
}

/// Deja constancia de que ya no hace falta ofrecer la importación.
fn finish(
    source: &Source,
    target: &Target,
    selection: Selection,
    report: &Report,
) -> Result<(), String> {
    if !selection.is_complete() || !report.issues.is_empty() || report.cancelled {
        return Ok(());
    }
    let mut registry = Registry::load(target);
    if report.trash.as_ref().is_some_and(|trash| trash.moved) {
        // Si vuelve a aparecer, son datos nuevos.
        registry.completed.remove(&source.root);
    } else {
        registry.completed.insert(source.root.clone());
    }
    registry.save(target)
}

fn root_fingerprint(source: &Source) -> Option<String> {
    fingerprint(&source.root, &REGENERABLE).ok()
}

/// Envía la carpeta original a la papelera solo si no se pierde nada.
fn discard(
    source: &Source,
    before: Option<&str>,
    selection: Selection,
    report: &Report,
    linked: bool,
    move_to_trash: impl FnOnce(&Path) -> Result<(), String>,
) -> TrashResult {
    let reason = if !selection.is_complete() {
        Some("selection")
    } else if report.cancelled || !report.issues.is_empty() {
        Some("issues")
    } else if let Some(reason) = source.undeletable() {
        Some(reason)
    } else if linked {
        Some("linkedInstances")
    } else if source.in_use() {
        Some("inUse")
    } else if before.is_none() || root_fingerprint(source).as_deref() != before {
        Some("changed")
    } else {
        None
    };
    if reason.is_some() {
        return TrashResult {
            moved: false,
            reason,
            detail: None,
        };
    }
    let error = move_to_trash(&source.root).err().or_else(|| {
        source
            .root
            .exists()
            .then(|| source.root.display().to_string())
    });
    TrashResult {
        moved: error.is_none(),
        reason: error.is_some().then_some("trash"),
        detail: error,
    }
}

/// Punto de montaje y bytes libres de cada disco.
fn disks() -> Vec<(PathBuf, u64)> {
    sysinfo::Disks::new_with_refreshed_list()
        .iter()
        .map(|disk| (disk.mount_point().to_path_buf(), disk.available_space()))
        .collect()
}

fn check_space(needs: &[(&Path, u64)], disks: &[(PathBuf, u64)]) -> Result<(), String> {
    let mut required: BTreeMap<&Path, (u64, u64)> = BTreeMap::new();
    for (path, bytes) in needs {
        // La carpeta puede no existir todavía: se usa su primer padre existente.
        let existing = path
            .ancestors()
            .find_map(|path| fs::canonicalize(path).ok())
            .unwrap_or_else(|| path.to_path_buf());
        let Some((mount, free)) = disks
            .iter()
            .filter(|(mount, _)| existing.starts_with(mount))
            .max_by_key(|(mount, _)| mount.components().count())
        else {
            continue;
        };
        required.entry(mount).or_insert((0, *free)).0 += bytes;
    }
    for (mount, (needed, free)) in required {
        if needed > 0 && needed.saturating_add(SPACE_MARGIN) > free {
            let megabytes = |bytes: u64| bytes.div_ceil(1024 * 1024).to_string();
            return Err(json_error(
                "CUBIC_IMPORT_SPACE",
                &[
                    ("disk", mount.display().to_string()),
                    ("needed", megabytes(needed + SPACE_MARGIN)),
                    ("free", megabytes(free)),
                ],
            ));
        }
    }
    Ok(())
}

struct InstanceJob<'a> {
    instance: &'a SourceInstance,
    fingerprint: String,
    tree: Tree,
    /// Contenido de su carpeta de juego propia, si está fuera de la instancia.
    game: Option<Tree>,
}

/// Une a `target` lo que falte; lo que ya exista distinto va al archivo.
struct MergeJob {
    item: &'static str,
    tree: Tree,
    target: PathBuf,
}

struct Importer<'a, 'b> {
    source: &'a Source,
    target: &'a Target,
    links: Links<'a>,
    control: &'a mut Control<'b>,
    registry: Registry,
    copied: Copied,
}

fn copy_files(
    source: &Source,
    target: &Target,
    selection: Selection,
    disks: &[(PathBuf, u64)],
    control: &mut Control,
) -> Result<Copied, String> {
    let root = fs::canonicalize(&source.root).map_err(|e| io_error(&source.root, e))?;
    let library = fs::canonicalize(source.shared_dir.join("content")).ok();
    let library_copy = target.shared.join("content");
    let mut importer = Importer {
        source,
        target,
        links: Links {
            root: &root,
            library: library.as_deref().map(|dir| (dir, library_copy.as_path())),
        },
        control: &mut *control,
        registry: Registry::load(target),
        copied: Copied::default(),
    };
    let result = importer.run(selection, disks);
    let mut copied = importer.copied;
    // Lo que ya se publicó sigue siendo válido y hay que mostrarlo.
    copied.report.cancelled = control.check().is_err();
    if !copied.report.cancelled {
        result?;
    }
    Ok(copied)
}

impl<'a> Importer<'a, '_> {
    fn run(&mut self, selection: Selection, disks: &[(PathBuf, u64)]) -> Result<(), String> {
        let (source, target) = (self.source, self.target);
        remove_leftovers(&target.instances);
        remove_leftovers(&target.data.join("themes"));
        if source.settings_invalid && (selection.settings || selection.accounts) {
            self.issue("settings.cub", code("CUBIC_IMPORT_SETTINGS"));
        }

        let mut merges = Vec::new();
        let mut plan = |importer: &mut Self, item, from: PathBuf, to: PathBuf| {
            if let Some(tree) = importer.scan(item, &from, |_| true)? {
                merges.push(MergeJob {
                    item,
                    tree,
                    target: to,
                });
            }
            Ok::<_, String>(())
        };
        if selection.instances {
            // Antes que las instancias, que enlazan a estos archivos.
            let content = source.shared_dir.join("content");
            plan(
                self,
                "shared/content",
                content,
                target.shared.join("content"),
            )?;
        }
        if selection.skins {
            let skins = source.root.join("skins");
            plan(self, "skins", skins, target.data.join("skins"))?;
        }
        if selection.themes {
            let wallpapers = source.root.join("wallpapers");
            plan(
                self,
                "wallpapers",
                wallpapers,
                target.data.join("wallpapers"),
            )?;
        }
        if selection.settings {
            let backups = source.root.join("settings").join(BACKUP_DIR);
            let to = target.data.join("settings").join(BACKUP_DIR);
            plan(self, BACKUP_DIR, backups, to)?;
        }
        let mut themes = Vec::new();
        if selection.themes {
            for id in source.themes() {
                let dir = source.root.join("themes").join(&id);
                if let Some(tree) = self.scan(&id, &dir, |_| true)? {
                    themes.push((id, tree));
                }
            }
        }
        let instances = if selection.instances {
            self.plan_instances()?
        } else {
            Vec::new()
        };
        let mut unknown = Vec::new();
        if selection.others {
            for (dir, archive, names) in source.unknown() {
                let item = dir.display().to_string();
                if let Some(tree) = self.scan(&item, &dir, |name| names.contains(name))? {
                    unknown.push((item, tree, target.archive().join(archive)));
                }
            }
        }

        let mut needs = Vec::new();
        for job in &merges {
            needs.push((job.target.as_path(), job.tree.missing_bytes(&job.target)));
        }
        for (_, tree) in &themes {
            needs.push((target.data.as_path(), tree.bytes()));
        }
        for (_, tree, archive) in &unknown {
            needs.push((archive.as_path(), tree.missing_bytes(archive)));
        }
        for job in &instances {
            let game = job.game.as_ref().map_or(0, |tree| tree.bytes());
            let bytes = job.tree.bytes() + game;
            needs.push((target.instances.as_path(), bytes));
        }
        check_space(&needs, disks)?;
        self.control.progress.total = needs.iter().map(|(_, bytes)| bytes).sum();

        for job in merges {
            self.control.phase("copying", job.item);
            let archive = target.archive().join(job.item);
            let result = job
                .tree
                .archive_conflicts(&job.target, &archive, self.control)
                .and_then(|()| job.tree.copy_missing(&job.target, self.control));
            self.settle(job.item, result)?;
        }
        for (item, tree, archive) in unknown {
            self.control.phase("copying", &item);
            let result = tree.archive(&archive, self.control);
            self.settle(&item, result)?;
        }
        if target.archive().is_dir() {
            self.copied.report.archive = Some(target.archive());
        }
        for (id, tree) in themes {
            self.control.phase("copying", &id);
            let result = self.copy_theme(&id, &tree);
            self.settle(&id, result)?;
        }
        for (from, to) in [("skins", "skins"), ("wallpapers", "wallpapers")] {
            let paths = (source.root.join(from), target.data.join(to));
            self.copied.paths.0.push(paths);
        }
        for job in instances {
            self.control.phase("copying", &job.instance.folder);
            let result = self.copy_instance(&job);
            self.settle(&job.instance.folder, result)?;
        }
        Ok(())
    }

    fn issue(&mut self, item: &str, error: String) {
        self.copied.report.issues.push(Issue::new(item, error));
    }

    /// Un fallo se apunta y no impide copiar el resto; una cancelación sí.
    fn settle(&mut self, item: &str, result: Result<(), String>) -> Result<(), String> {
        self.control.check()?;
        if let Err(error) = result {
            tracing::warn!(item, error, "No se pudo importar");
            self.issue(item, error);
        }
        Ok(())
    }

    fn scan(
        &mut self,
        item: &str,
        dir: &Path,
        keep: impl Fn(&str) -> bool,
    ) -> Result<Option<Tree>, String> {
        self.control.check()?;
        if !dir.exists() {
            return Ok(None);
        }
        match Tree::scan(dir, self.links, self.control.cancelled, keep) {
            Ok(tree) => {
                for path in &tree.skipped {
                    let path = path.display().to_string();
                    self.issue(item, json_error("CUBIC_IMPORT_SKIPPED", &[("path", path)]));
                }
                Ok((!tree.is_empty()).then_some(tree))
            }
            Err(error) => {
                self.settle(item, Err(error))?;
                Ok(None)
            }
        }
    }

    fn plan_instances(&mut self) -> Result<Vec<InstanceJob<'a>>, String> {
        let source = self.source;
        for folder in &source.invalid {
            self.issue(folder, code("CUBIC_IMPORT_INSTANCE"));
        }
        let present: HashSet<String> = fs::read_dir(&self.target.instances)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| Some(read_instance(&entry.path())?["uuid"].as_str()?.to_string()))
            .collect();
        let mut jobs = Vec::new();
        for instance in &source.instances {
            let folder = &instance.folder;
            let current = match fingerprint(&instance.path, &["logs"]) {
                Ok(current) => current,
                Err(error) => {
                    self.issue(folder, io_error(&instance.path, error));
                    continue;
                }
            };
            if present.contains(&instance.uuid) {
                if self.registry.instances.get(&instance.uuid) == Some(&current) {
                    self.copied.report.unchanged += 1;
                } else {
                    self.issue(folder, code("CUBIC_IMPORT_EXISTS"));
                }
                continue;
            }
            // El registro guarda rutas del original: Prime lo restauraría allí.
            if instance.path.join(JOURNAL_DIR).exists() {
                self.issue(folder, code("CUBIC_IMPORT_PENDING"));
                continue;
            }
            let game_dir = external_game_dir(instance);
            if let Some(dir) = &game_dir
                && !dir.is_dir()
            {
                let path = dir.display().to_string();
                self.issue(
                    folder,
                    json_error("CUBIC_IMPORT_SKIPPED", &[("path", path)]),
                );
                continue;
            }
            let Some(tree) = self.scan(folder, &instance.path, |name| name != "logs")? else {
                continue;
            };
            let game = match &game_dir {
                Some(dir) => self.scan(folder, dir, |name| name != "logs")?,
                None => None,
            };
            self.copied.linked |= source.custom_instances && tree.linked_to_root;
            jobs.push(InstanceJob {
                instance,
                fingerprint: current,
                tree,
                game,
            });
        }
        Ok(jobs)
    }

    /// Prepara la instancia aparte y la publica con un `rename`: un corte nunca
    /// deja una a medias en la lista.
    fn copy_instance(&mut self, job: &InstanceJob) -> Result<(), String> {
        let instance = job.instance;
        let root = &self.target.instances;
        fs::create_dir_all(root).map_err(|e| io_error(root, e))?;
        let stage = tempfile::Builder::new()
            .prefix(STAGING_PREFIX)
            .tempdir_in(root)
            .map_err(|e| io_error(root, e))?;
        let name = free_name(root, &instance.folder);
        let dir = stage.path().join(&name);
        if let Some(game) = &job.game {
            game.copy_missing(&dir, self.control)?;
            let archive = self.target.archive().join("instances").join(&name);
            job.tree.archive_conflicts(&dir, &archive, self.control)?;
        }
        job.tree.copy_missing(&dir, self.control)?;
        self.rewrite(instance, &name, &dir)?;
        if InstanceData::load_from(stage.path(), &name).is_none() {
            return Err(code("CUBIC_IMPORT_INSTANCE"));
        }
        let after =
            fingerprint(&instance.path, &["logs"]).map_err(|e| io_error(&instance.path, e))?;
        if after != job.fingerprint {
            return Err(code("CUBIC_IMPORT_CHANGED"));
        }
        // Antes de publicarla: si se corta justo después, se reconoce como propia.
        self.registry.instances.insert(instance.uuid.clone(), after);
        self.registry.save(self.target)?;
        let destination = root.join(&name);
        fs::rename(&dir, &destination).map_err(|e| io_error(&destination, e))?;
        self.copied.report.instances.push(name);
        Ok(())
    }

    /// Se edita como JSON para conservar los campos que Prime no conoce.
    fn rewrite(&self, instance: &SourceInstance, name: &str, dir: &Path) -> Result<(), String> {
        let mut data =
            read_instance(&instance.path).ok_or_else(|| code("CUBIC_IMPORT_INSTANCE"))?;
        let mut paths = vec![(instance.path.clone(), self.target.instances.join(name))];
        paths.extend(self.copied.paths.0.iter().cloned());
        let paths = PathMap(paths);
        data["name"] = name.into();
        if !data["last_played"].is_u64() {
            data["last_played"] = 0.into();
        }
        for key in ["icon", "cover_image", "game_dir"] {
            if let Some(path) = data[key].as_str() {
                data[key] = paths.apply(path).into();
            }
        }
        if external_game_dir(instance).is_some() {
            data["game_dir"] = Value::Null;
        }
        let path = dir.join("instance.cub");
        let bytes = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
        crate::core::atomic_file::write(&path, &bytes).map_err(|e| io_error(&path, e))
    }

    fn copy_theme(&mut self, id: &str, tree: &Tree) -> Result<(), String> {
        let source = self.source.root.join("themes").join(id);
        let root = self.target.data.join("themes");
        fs::create_dir_all(&root).map_err(|e| io_error(&root, e))?;
        for number in 1.. {
            let candidate = match number {
                1 => id.to_string(),
                2 => format!("{id}-cubic"),
                _ => format!("{id}-cubic-{}", number - 1),
            };
            let destination = root.join(&candidate);
            if destination.exists() {
                if !same_content(&source, &destination).map_err(|e| io_error(&destination, e))? {
                    continue;
                }
            } else {
                let stage = tempfile::Builder::new()
                    .prefix(STAGING_PREFIX)
                    .tempdir_in(&root)
                    .map_err(|e| io_error(&root, e))?;
                let dir = stage.path().join(&candidate);
                tree.copy_missing(&dir, self.control)?;
                fs::rename(&dir, &destination).map_err(|e| io_error(&destination, e))?;
            }
            self.copied.themes.insert(id.to_string(), candidate);
            break;
        }
        Ok(())
    }
}

/// Carpeta de juego propia que está fuera de la carpeta de la instancia.
fn external_game_dir(instance: &SourceInstance) -> Option<PathBuf> {
    let data = read_instance(&instance.path)?;
    let dir = PathBuf::from(data.get("game_dir")?.as_str()?);
    (!dir.starts_with(&instance.path)).then_some(dir)
}

/// Nombre válido en Prime que no usa ninguna otra instancia.
fn free_name(root: &Path, folder: &str) -> String {
    let base: String = folder
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control() && !r#"/\<>:"|?*"#.contains(*c))
        .collect();
    let base = match base.trim().trim_matches('.') {
        "" => "CubicLauncher",
        base => base,
    };
    // Windows y macOS no distinguen mayúsculas en los nombres de carpeta.
    let taken: HashSet<String> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
        .collect();
    let max = usize::from(MAX_LEN);
    let mut number = 1;
    loop {
        let suffix = match number {
            1 => String::new(),
            _ => format!(" ({number})"),
        };
        let length = base.len().min(max - suffix.len());
        let name = format!("{}{suffix}", base[..length].trim_end());
        if !taken.contains(&name.to_lowercase()) && validate_instance_name(&name).is_ok() {
            return name;
        }
        number += 1;
    }
}

/// Copias a medias de una importación interrumpida.
fn remove_leftovers(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let staged = entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGING_PREFIX);
        if staged
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
            && let Err(error) = fs::remove_dir_all(entry.path())
        {
            tracing::warn!("No se pudo limpiar {:?}: {error}", entry.path());
        }
    }
}

#[cfg(test)]
#[path = "../../tests/services/cubic_import.rs"]
mod tests;
