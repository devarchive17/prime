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
    pub fn scan(dir: &Path, links: Links, cancelled: &AtomicBool) -> Result<Self, String> {
        let mut tree = Self::default();
        let top = fs::canonicalize(dir).map_err(|e| io_error(dir, e))?;
        let mut walk = Walk {
            dir,
            links,
            cancelled,
            ancestors: HashSet::from([top.clone()]),
            top,
        };
        walk.visit_dir(Path::new(""), &mut tree)?;
        Ok(tree)
    }

    /// Deja `last` para el final: una versión solo debe verse instalada cuando
    /// ya están las librerías y recursos que usa.
    pub fn copy_last(&mut self, last: &str) {
        self.entries
            .sort_by_key(|entry| entry.relative.starts_with(last));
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
            #[cfg(unix)]
            match &entry.node {
                Node::Link(text) => {
                    std::os::unix::fs::symlink(text, &destination)
                        .map_err(|e| io_error(&destination, e))?;
                    continue;
                }
                Node::Blob(blob) if blob.is_file() => {
                    std::os::unix::fs::symlink(blob, &destination)
                        .map_err(|e| io_error(&destination, e))?;
                    continue;
                }
                _ => {}
            }
            copy_file(&entry.source, &destination, control)?;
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

/// `true` si ambas carpetas tienen los mismos archivos con el mismo contenido.
pub(super) fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    if a.is_file() && b.is_file() {
        return Ok(fs::metadata(a)?.len() == fs::metadata(b)?.len()
            && hash_file(a)? == hash_file(b)?);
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
