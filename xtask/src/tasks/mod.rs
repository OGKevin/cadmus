//! Task implementations for `cadmuscli`.
//!
//! `cargo xtask` remains a debug `cargo run` alias for this package.
//!
//! Each sub-module corresponds to one top-level subcommand.  Shared utilities
//! live in [`util`].

pub mod bench;
pub mod build_kobo;
pub mod build_libs;
pub mod bundle;
pub mod ci;
pub mod clippy;
pub mod completions;
pub mod copy_from_main;
pub mod dist;
pub mod docs;
pub mod download_assets;
pub mod download_fonts;
pub mod fmt;
pub mod init_submodules;
pub mod install_importer;
pub mod kobo;
pub mod list_devices;
pub mod run_emulator;
pub mod setup;
pub mod sqlx_prepare;
pub mod test;
pub mod util;
