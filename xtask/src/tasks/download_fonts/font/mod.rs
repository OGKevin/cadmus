//! Bundled font sources for [`super::run`].
//!
//! Each submodule corresponds to one upstream (ebook-fonts, Libertinus, Noto,
//! Source Code, Google Fonts) and exposes its own [`install`](ebook::install)
//! and [`is_complete`](ebook::is_complete).  [`install`] and [`is_complete`]
//! at this level orchestrate every source.

use std::path::Path;

use anyhow::{Context, Result};

use build_deps::git::submodules::ensure_font_submodules;

pub mod ebook;
pub mod google;
pub mod libertinus;
pub mod noto;
pub mod source_code;

/// Installs every bundled font source into `fonts_dir`.
///
/// Downloads are cached under `root/.cache/`.  Submodule-backed sources rely on
/// [`ensure_font_submodules`] from `build-deps`, which initialises missing font
/// repositories without moving an initialised one off the user's commit.
/// Existing destination files are left untouched.
///
/// # Errors
///
/// Returns an error if a font submodule is not at its pinned commit or any
/// source fails to download or extract.
pub async fn install(root: &Path, fonts_dir: &Path) -> Result<()> {
    let root_path = root.to_path_buf();
    crate::blocking(move || {
        ensure_font_submodules(&root_path).context("failed to initialise font submodules")
    })
    .await?;
    ebook::install(root, fonts_dir).await?;
    libertinus::install(root, fonts_dir).await?;
    let root_path = root.to_path_buf();
    let fonts_path = fonts_dir.to_path_buf();
    crate::blocking(move || noto::install(&root_path, &fonts_path)).await?;
    source_code::install(root, fonts_dir).await?;
    let root_path = root.to_path_buf();
    let fonts_path = fonts_dir.to_path_buf();
    crate::blocking(move || google::install(&root_path, &fonts_path)).await?;
    Ok(())
}

/// Returns `true` when every bundled font source is already present in `fonts_dir`.
pub fn is_complete(root: &Path, fonts_dir: &Path) -> bool {
    ebook::is_complete(fonts_dir)
        && libertinus::is_complete(fonts_dir)
        && noto::is_complete(root, fonts_dir)
        && source_code::is_complete(fonts_dir)
        && google::is_complete(root, fonts_dir)
}
