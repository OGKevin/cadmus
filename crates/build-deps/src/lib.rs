//! Build helpers shared between the `cadmus` crate's `build.rs` and
//! the `xtask` binary.
//!
//! The crate is intentionally free of UI and runtime logic: it owns
//! the recipes and orchestration required to produce the third-party
//! C/C++ artifacts the rest of the workspace links against, namely
//! MuPDF, libwebp and the small set of compression and font libraries
//! that come with the Kobo build.
//!
//! Consumers should treat the public API in this crate as a stable
//! contract: a single public entry point per concern.
//!
//! # Native vs Kobo
//!
//! Two build flows are supported and they are intentionally kept
//! separate:
//!
//! * The **native** flow (Linux or macOS development hosts) uses
//!   system libraries through `pkg-config` and is exposed by
//!   [`build::native`]. The MuPDF source tree is copied into a
//!   per-target directory, MuPDF patches from `build-scripts/mupdf/` are
//!   applied, and
//!   that patched tree is the canonical source of truth used both for
//!   the compiled library and for the `mupdf_wrapper` C glue.
//! * The **Kobo** cross-build targets `arm-unknown-linux-gnueabihf`
//!   and is exposed by [`build::kobo`]. All libraries are built from
//!   source from the git submodules under `thirdparty/`, with
//!   per-library recipes in [`build::kobo::recipes`] and the final
//!   `libmupdf.so` produced by [`build::kobo::mupdf`].
//!
//! Both flows rely on the git submodules declared in `.gitmodules`.
//! [`git::submodules::ensure_submodules`] initialises the non-font submodules
//! before any other function is called; the bundled font repositories are
//! handled separately through [`git::submodules::ensure_font_submodules`].

pub mod api_codegen;
pub mod bindings;
pub mod build;
pub mod build_metadata;
pub mod cargo_features;
pub mod cmd;
pub mod git;
pub mod lock;
pub mod manifest;
pub mod markers;
pub mod openapi;
pub mod patches;
pub mod thirdparty_versions;
pub mod utils;
pub mod versions;
