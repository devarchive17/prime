//! Modelo del contenido gestionado por `ContainerManager`.
//!
//! El manifiesto se guarda dentro de `instance.cub`: una sola escritura
//! atómica (`ConfinedDir::write`) publica instancia y contenido juntos.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ContentKind {
    #[default]
    #[serde(rename = "mod")]
    Mod,
    #[serde(rename = "resourcepack")]
    ResourcePack,
    #[serde(rename = "shaderpack")]
    ShaderPack,
    #[serde(rename = "world")]
    World,
    /// Tipo escrito por una versión futura: se conserva, pero no se despliega.
    #[serde(other)]
    Unknown,
}

impl ContentKind {
    /// Subdirectorio del gameDir donde se enlaza este tipo.
    pub fn dir_name(self) -> Option<&'static str> {
        match self {
            Self::Mod => Some("mods"),
            Self::ResourcePack => Some("resourcepacks"),
            Self::ShaderPack => Some("shaderpacks"),
            Self::World => Some("saves"),
            Self::Unknown => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Symlink,
    Hardlink,
    Copy,
    /// Entrada antigua (`local`) de versiones previas: el archivo vive
    /// suelto en el gameDir y ya no se gestiona; se conserva al cargar.
    #[serde(other)]
    Legacy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentStorage {
    Exclusive,
    Global,
}

fn default_content_storage() -> ContentStorage {
    ContentStorage::Global
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerContentEntry {
    /// sha1 hex del archivo; identifica el blob en el store compartido.
    pub id: String,
    /// Nombre con el que se enlaza en el gameDir.
    pub file_name: String,
    pub kind: ContentKind,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub added_at: u64,
    /// Cómo está enlazado en el gameDir. `None` = entrada legacy sin gestionar.
    #[serde(default)]
    pub link_kind: Option<LinkKind>,
    /// Contenedor exclusivo compartido del que se importó este recurso.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_container_id: Option<String>,
    /// Calculado al servir el manifiesto (origen ausente o archivo roto);
    /// nunca se persiste como verdadero.
    #[serde(default)]
    pub broken: bool,
    /// Del pack y con el pack bloqueado; se deriva del PackState en el
    /// backend al servir. Nunca se persiste ni se cree lo que envíe el frontend.
    #[serde(default)]
    pub pack_locked: bool,
}

impl ContainerContentEntry {
    /// Normaliza el id a minúsculas y valida sus campos.
    pub fn validate(&mut self) -> Result<(), String> {
        self.id.make_ascii_lowercase();
        if self.id.len() != 40 || !self.id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "sha1 inválido en el contenido '{}'",
                self.file_name
            ));
        }
        crate::core::validate_filename(&self.file_name)
            .map_err(|e| format!("Nombre de archivo de contenido inválido: {e}"))?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_content_storage")]
    pub content_storage: ContentStorage,
    #[serde(default)]
    pub shared_with_others: bool,
    #[serde(default)]
    pub entries: Vec<ContainerContentEntry>,
}

impl Default for ContainerManifest {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            content_storage: ContentStorage::Global,
            shared_with_others: false,
            entries: Vec::new(),
        }
    }
}

impl ContainerManifest {
    pub fn normalize(&mut self) {
        for entry in &mut self.entries {
            entry.id.make_ascii_lowercase();
        }
    }

    pub fn validate(&mut self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "Manifiesto con schema_version {} no soportado",
                self.schema_version
            ));
        }
        self.entries
            .iter_mut()
            .try_for_each(ContainerContentEntry::validate)
    }
}

/// Un gameDir propio debe ser una ruta absoluta fuera de la raíz del sistema.
pub fn validate_game_dir(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("El gameDir debe ser una ruta absoluta".into());
    }
    if path.parent().is_none() {
        return Err("El gameDir no puede ser la raíz del sistema".into());
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("El gameDir no puede contener '..'".into());
    }
    Ok(())
}
