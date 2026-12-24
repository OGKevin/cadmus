//! `cadmuscli init-submodules` — initialise missing git submodules.
//!
//! Initialises every submodule declared in `.gitmodules` that is not yet
//! checked out, leaving already initialised submodules at their current
//! commits. Bundled font submodules are included only when the workspace
//! `fonts/` directory is incomplete.

use anyhow::Result;

use build_deps::git::submodules;

use super::download_fonts;
use super::util::workspace;

/// Initialise every missing git submodule.
///
/// Font repositories are initialised only when the bundled fonts are
/// incomplete. Prints one line when nothing needed initialisation.
///
/// # Errors
///
/// Returns an error when the workspace root cannot be determined,
/// `.gitmodules` is missing, or a git submodule command fails.
pub fn run() -> Result<()> {
    let root = workspace::root()?;
    let fonts_dir = root.join("fonts");
    let include_fonts = !download_fonts::all_fonts_present(&root, &fonts_dir);
    submodules::init_missing(&root, include_fonts)
}
