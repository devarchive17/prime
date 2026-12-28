//! Copia verificada de árboles de archivos. El origen nunca se abre para escribir.

use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use super::{Progress, code};

const BUFFER: usize = 256 * 1024;

enum Node {
    Dir,
    File(u64),
    /// Enlace relativo que no sale del árbol copiado: se recrea tal cual.
    #[cfg_attr(windows, allow(dead_code))]
    Link(PathBuf),
    /// Archivo de la biblioteca Global: se enlaza a la copia de Prime.
    #[cfg_attr(windows, allow(dead_code))]
    Blob(PathBuf),
}

struct Entry {
    source: PathBuf,
    relative: PathBuf,
    node: Node,
}

impl Entry {
    fn create(&self, destination: &Path, control: &mut Control) -> Result<(), String> {
        #[cfg(unix)]
        {
            let link = match &self.node {
                Node::Link(text) => Some(text),
                Node::Blob(blob) if blob.is_file() => Some(blob),
                _ => None,
            };
            if let Some(link) = link {
                return std::os::unix::fs::symlink(link, destination)
                    .map_err(|e| io_error(destination, e));
            }
        }
        copy_file(&self.source, destination, control)
    }

    fn archive(&self, archive: &Path, control: &mut Control) -> Result<(), String> {
        control.check()?;
        let destination = archive.join(&self.relative);
        let folder = match self.node {
            Node::Dir => Some(destination.as_path()),
            _ => destination.parent(),
        };
        if let Some(folder) = folder {
            fs::create_dir_all(folder).map_err(|e| io_error(folder, e))?;
        }
        if let Node::Dir = self.node {
            return Ok(());
        }
        let name = self.relative.file_name().unwrap_or_default();
        let mut candidate = destination.clone();
        for number in 2.. {
            if fs::symlink_metadata(&candidate).is_err() {
                return self.create(&candidate, control);
            }
            if same_file(&self.source, &candidate)? {
                break;
            }
            candidate = destination.with_file_name(format!("{}.{number}", name.to_string_lossy()));
        }
        Ok(())
    }
}

/// Cómo resolver los enlaces encontrados durante la copia.
#[derive(Clone, Copy)]
pub(super) struct Links<'a> {
    /// Raíz canónica de los datos de CubicLauncher.
    pub root: &'a Path,
    /// Biblioteca de origen (canónica) y su copia en Prime.
    pub library: Option<(&'a Path, &'a Path)>,
}

#[derive(Default)]
pub(super) struct Tree {
    entries: Vec<Entry>,
    /// Enlaces rotos y archivos especiales, que no se pueden copiar.
    pub skipped: Vec<PathBuf>,
    /// Algún enlace apunta dentro de los datos de CubicLauncher.
    pub linked_to_root: bool,
}

impl Tree {
    /// `keep` decide qué entradas del primer nivel se incluyen.
    pub fn scan(
        dir: &Path,
        links: Links,
        cancelled: &AtomicBool,
        keep: impl Fn(&str) -> bool,
    ) -> Result<Self, String> {
        let mut tree = Self::default();
        let top = fs::canonicalize(dir).map_err(|e| io_error(dir, e))?;
        let mut walk = Walk {
            dir,
            links,
            cancelled,
            ancestors: HashSet::from([top.clone()]),
            top,
        };
        for entry in fs::read_dir(dir).map_err(|e| io_error(dir, e))? {
            let name = entry.map_err(|e| io_error(dir, e))?.file_name();
            if keep(&name.to_string_lossy()) {
                walk.visit(Path::new(&name), &mut tree)?;
            }
        }
        Ok(tree)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn bytes(&self) -> u64 {
        self.entries
            .iter()
            .map(|entry| match entry.node {
                Node::File(len) => len,
                _ => 0,
            })
            .sum()
    }

    /// Bytes que faltan en `target`.
    pub fn missing_bytes(&self, target: &Path) -> u64 {
        self.entries
            .iter()
            .filter_map(|entry| match entry.node {
                Node::File(len) if !target.join(&entry.relative).exists() => Some(len),
                _ => None,
            })
            .sum()
    }

    /// Copia lo que falte en `target`; lo que ya existe no se toca.
    pub fn copy_missing(&self, target: &Path, control: &mut Control) -> Result<(), String> {
        fs::create_dir_all(target).map_err(|e| io_error(target, e))?;
        for entry in &self.entries {
            control.check()?;
            let destination = target.join(&entry.relative);
            if let Node::Dir = entry.node {
                fs::create_dir_all(&destination).map_err(|e| io_error(&destination, e))?;
                continue;
            }
            if fs::symlink_metadata(&destination).is_ok() {
                continue;
            }
            entry.create(&destination, control)?;
        }
        Ok(())
    }

    /// Guarda en `archive` lo que en `target` ya existía con otro contenido.
    pub fn archive_conflicts(
        &self,
        target: &Path,
        archive: &Path,
        control: &mut Control,
    ) -> Result<(), String> {
        for entry in &self.entries {
            let existing = target.join(&entry.relative);
            if matches!(entry.node, Node::File(_))
                && fs::symlink_metadata(&existing).is_ok()
                && !same_file(&entry.source, &existing)?
            {
                entry.archive(archive, control)?;
            }
        }
        Ok(())
    }

    /// Copia todo en `archive`. Un archivo distinto con el mismo nombre no se
    /// reemplaza: el nuevo se guarda numerado.
    pub fn archive(&self, archive: &Path, control: &mut Control) -> Result<(), String> {
        for entry in &self.entries {
            entry.archive(archive, control)?;
        }
        Ok(())
    }
}

struct Walk<'a> {
    dir: &'a Path,
    top: PathBuf,
    links: Links<'a>,
    cancelled: &'a AtomicBool,
    /// Solo corta ciclos: una carpeta enlazada desde dos sitios se copia en ambos.
    ancestors: HashSet<PathBuf>,
}

impl Walk<'_> {
    fn visit_dir(&mut self, relative: &Path, tree: &mut Tree) -> Result<(), String> {
        let path = self.dir.join(relative);
        for entry in fs::read_dir(&path).map_err(|e| io_error(&path, e))? {
            let entry = entry.map_err(|e| io_error(&path, e))?;
            self.visit(&relative.join(entry.file_name()), tree)?;
        }
        Ok(())
    }

    fn visit(&mut self, relative: &Path, tree: &mut Tree) -> Result<(), String> {
        check(self.cancelled)?;
        let source = self.dir.join(relative);
        let link = fs::symlink_metadata(&source).map_err(|e| io_error(&source, e))?;
        let Ok(canonical) = fs::canonicalize(&source) else {
            tree.skipped.push(source);
            return Ok(());
        };
        let meta = fs::metadata(&source).map_err(|e| io_error(&source, e))?;
        if link.file_type().is_symlink() {
            tree.linked_to_root |= canonical.starts_with(self.links.root);
            if let Some(node) = self.link_node(&source, &canonical, &meta) {
                tree.entries.push(Entry {
                    source,
                    relative: relative.to_path_buf(),
                    node,
                });
                return Ok(());
            }
        }
        let node = if meta.is_dir() {
            Node::Dir
        } else if meta.is_file() {
            Node::File(meta.len())
        } else {
            tree.skipped.push(source);
            return Ok(());
        };
        let is_dir = matches!(node, Node::Dir);
        if is_dir && !self.ancestors.insert(canonical.clone()) {
            return Ok(());
        }
        tree.entries.push(Entry {
            source,
            relative: relative.to_path_buf(),
            node,
        });
        if is_dir {
            self.visit_dir(relative, tree)?;
            self.ancestors.remove(&canonical);
        }
        Ok(())
    }

    /// Windows exige permisos especiales para crear enlaces: allí se copia
    /// siempre el contenido.
    fn link_node(&self, source: &Path, canonical: &Path, meta: &fs::Metadata) -> Option<Node> {
        if cfg!(windows) {
            return None;
        }
        if meta.is_file()
            && let Some((library, copy)) = self.links.library
            && let Ok(blob) = canonical.strip_prefix(library)
        {
            return Some(Node::Blob(copy.join(blob)));
        }
        let text = fs::read_link(source).ok()?;
        (text.is_relative() && canonical.starts_with(&self.top)).then_some(Node::Link(text))
    }
}

pub(super) struct Control<'a> {
    pub cancelled: &'a AtomicBool,
    pub progress: Progress,
    pub send: &'a dyn Fn(&Progress),
    last: Instant,
}

impl<'a> Control<'a> {
    pub fn new(cancelled: &'a AtomicBool, send: &'a dyn Fn(&Progress)) -> Self {
        Self {
            cancelled,
            progress: Progress::default(),
            send,
            last: Instant::now(),
        }
    }

    pub fn check(&self) -> Result<(), String> {
        check(self.cancelled)
    }

    pub fn phase(&mut self, phase: &'static str, item: &str) {
        self.progress.phase = phase;
        self.progress.item = item.to_string();
        (self.send)(&self.progress);
    }

    fn advance(&mut self, bytes: u64) {
        self.progress.copied += bytes;
        if self.last.elapsed() >= Duration::from_millis(100) {
            (self.send)(&self.progress);
            self.last = Instant::now();
        }
    }
}

fn check(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(code("CUBIC_IMPORT_CANCELLED"));
    }
    Ok(())
}

/// Escribe en un temporal, relee lo escrito y solo entonces publica el archivo.
fn copy_file(source: &Path, destination: &Path, control: &mut Control) -> Result<(), String> {
    let parent = destination
        .parent()
        .ok_or_else(|| io_error(destination, io::ErrorKind::InvalidInput.into()))?;
    let failed = |e| io_error(source, e);
    let mut input = fs::File::open(source).map_err(failed)?;
    let meta = input.metadata().map_err(failed)?;
    let mut output = tempfile::NamedTempFile::new_in(parent).map_err(|e| io_error(parent, e))?;
    let mut hasher = Sha1::new();
    let mut buffer = vec![0u8; BUFFER];
    loop {
        control.check()?;
        let read = input.read(&mut buffer).map_err(failed)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output
            .write_all(&buffer[..read])
            .map_err(|e| io_error(destination, e))?;
        control.advance(read as u64);
    }
    if hash_file(output.path()).map_err(|e| io_error(destination, e))? != hasher.finalize()[..] {
        return Err(super::json_error(
            "CUBIC_IMPORT_VERIFY",
            &[("path", source.display().to_string())],
        ));
    }
    // La fecha invalida cachés de Minecraft y del launcher; conservarla evita
    // que vuelvan a analizar cada archivo.
    if let Ok(modified) = meta.modified() {
        let _ = output.as_file().set_modified(modified);
    }
    fs::set_permissions(output.path(), meta.permissions()).map_err(|e| io_error(destination, e))?;
    output
        .persist_noclobber(destination)
        .map_err(|e| io_error(destination, e.error))?;
    Ok(())
}

fn hash_file(path: &Path) -> io::Result<Vec<u8>> {
    let mut hasher = Sha1::new();
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0u8; BUFFER];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hasher.finalize().to_vec());
        }
        hasher.update(&buffer[..read]);
    }
}

/// Resume nombres, tamaños y fechas de un árbol sin seguir enlaces, para saber
/// si CubicLauncher lo cambió. `ignored` son entradas del primer nivel.
pub(super) fn fingerprint(dir: &Path, ignored: &[&str]) -> io::Result<String> {
    fn visit(dir: &Path, ignored: &[&str], hasher: &mut Sha1) -> io::Result<()> {
        let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name();
            if ignored.iter().any(|ignored| name == **ignored) {
                continue;
            }
            let meta = entry.metadata()?;
            hasher.update(name.as_encoded_bytes());
            hasher.update([0]);
            if meta.is_dir() {
                hasher.update(b"<");
                visit(&entry.path(), &[], hasher)?;
                hasher.update(b">");
                continue;
            }
            let modified = meta
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            hasher.update(meta.len().to_le_bytes());
            hasher.update(modified.as_nanos().to_le_bytes());
        }
        Ok(())
    }
    let mut hasher = Sha1::new();
    visit(dir, ignored, &mut hasher)?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn same_file(a: &Path, b: &Path) -> Result<bool, String> {
    same_content(a, b).map_err(|e| io_error(a, e))
}

/// `true` si ambas rutas tienen los mismos archivos con el mismo contenido.
pub(super) fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    if a.is_file() && b.is_file() {
        return Ok(
            fs::metadata(a)?.len() == fs::metadata(b)?.len() && hash_file(a)? == hash_file(b)?
        );
    }
    if !(a.is_dir() && b.is_dir()) {
        return Ok(false);
    }
    let names = |dir: &Path| -> io::Result<HashSet<_>> {
        fs::read_dir(dir)?
            .map(|entry| Ok(entry?.file_name()))
            .collect()
    };
    let entries = names(a)?;
    if entries != names(b)? {
        return Ok(false);
    }
    for name in entries {
        if !same_content(&a.join(&name), &b.join(&name))? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn io_error(path: &Path, error: io::Error) -> String {
    super::json_error(
        "CUBIC_IMPORT_IO",
        &[
            ("path", path.display().to_string()),
            ("error", error.to_string()),
        ],
    )
}
