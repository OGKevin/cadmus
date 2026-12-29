//! Filesystem helpers.

use std::io;
use std::path::Path;

/// Reads the filesystem statistics of the device that holds `path`.
///
/// `statvfs(2)` has no async equivalent, so it runs on the blocking pool.
pub(crate) async fn filesystem_stats(path: &Path) -> io::Result<nix::sys::statvfs::Statvfs> {
    let path = path.to_owned();
    let stats = crate::runtime::spawn_blocking(move || {
        nix::sys::statvfs::statvfs(&path).map_err(io::Error::from)
    })
    .await
    .map_err(io::Error::other)??;
    Ok(stats)
}
