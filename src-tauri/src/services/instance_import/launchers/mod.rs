//! Providers de importación para launchers de terceros.
//!
//! Cada submódulo implementa `InstanceImporter` para un formato concreto.

mod cubic;
mod legacy;
pub(super) mod multimc;

pub use cubic::CubicProvider;
pub use legacy::LegacyProvider;
pub use multimc::MultimcProvider;

#[cfg(test)]
pub(super) use cubic::create_cubic_instance;
#[cfg(test)]
pub(super) use legacy::create_legacy_instance;
