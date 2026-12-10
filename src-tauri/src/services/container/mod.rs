mod manager;
mod model;
mod store;

pub use manager::{ContainerManager, ContainerSummary, sync_options_txt};
pub use model::{ContainerContentEntry, ContainerManifest, ContentKind, validate_game_dir};
pub use store::{
    AvailableContent, Linker, content_root, entry_broken, register_global, register_local,
};

#[cfg(test)]
#[path = "../../tests/services/container.rs"]
mod tests;
