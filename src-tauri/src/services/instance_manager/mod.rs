mod manager;
mod status;

pub(crate) mod data;
pub(crate) mod handle;

pub use data::{ContainerCard, InstOverrides, InstanceDto};
pub(crate) use data::{InstanceData, MAX_LEN, validate_instance_name};
pub use handle::{InstanceFilesGuard, InstanceHandle};
pub(crate) use manager::DELETION_DIR;
pub use manager::{InstanceManager, register_kill_sender, signal_kill, unregister_kill_sender};
pub use status::InstanceStatus;
