//! Library collection requests.

use super::convert::{library_finished, library_finished_wire};
use super::rows;
use crate::api::proto;
use crate::fl;
use crate::settings::{LibrarySettings, Settings};
use crate::view::Hub;
use connectrpc::ConnectError;
use std::path::{Path, PathBuf};

pub(super) fn library_message(library: &LibrarySettings) -> proto::Library {
    proto::Library {
        name: library.name.clone(),
        path: absolute_path_text(&library.path),
        finished: library_finished_wire(library.finished),
        ..Default::default()
    }
}

/// Absolute display path. `.` becomes the process current directory.
fn absolute_path_text(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

async fn require_directory(path: &Path) -> Result<(), ConnectError> {
    if tokio::fs::metadata(path)
        .await
        .is_ok_and(|meta| meta.is_dir())
    {
        Ok(())
    } else {
        Err(ConnectError::invalid_argument("path is not a directory"))
    }
}

/// Resolves a library by position and path together, so stale data never lands
/// on another library.
fn resolve(settings: &Settings, index: u32, path_key: &str) -> Result<usize, ConnectError> {
    usize::try_from(index)
        .ok()
        .filter(|&index| {
            settings
                .libraries
                .get(index)
                .is_some_and(|library| absolute_path_text(&library.path) == path_key)
        })
        .ok_or_else(|| ConnectError::failed_precondition("library no longer exists at that index"))
}

pub(super) async fn add(
    request: &proto::AddLibraryRequest,
    hub: &Hub,
    settings: &mut Settings,
) -> Result<(), ConnectError> {
    let name = request.name.trim();
    let name = if name.is_empty() {
        fl!("untitled")
    } else {
        name.to_owned()
    };
    let path = if request.path.trim().is_empty() {
        LibrarySettings::default().path
    } else {
        PathBuf::from(&request.path)
    };
    require_directory(&path).await?;
    let finished = request
        .finished
        .map(library_finished)
        .transpose()?
        .flatten();
    settings.libraries.push(LibrarySettings {
        name,
        path,
        finished,
        ..Default::default()
    });
    rows::libraries_changed(hub);
    Ok(())
}

pub(super) async fn update(
    request: &proto::UpdateLibraryRequest,
    hub: &Hub,
    settings: &mut Settings,
) -> Result<(), ConnectError> {
    let index = resolve(settings, request.index, &request.path_key)?;
    let name = request
        .name
        .as_deref()
        .map(|name| {
            let name = name.trim();
            if name.is_empty() {
                Err(ConnectError::invalid_argument("library name is empty"))
            } else {
                Ok(name.to_owned())
            }
        })
        .transpose()?;
    let path = match request.path.as_ref() {
        Some(path) => {
            let path = PathBuf::from(path);
            require_directory(&path).await?;
            Some(path)
        }
        None => None,
    };
    let finished = request.finished.map(library_finished).transpose()?;
    let library = &mut settings.libraries[index];
    if let Some(name) = name {
        library.name = name;
    }
    if let Some(path) = path {
        library.path = path;
    }
    if let Some(finished) = finished {
        library.finished = finished;
    }
    rows::libraries_changed(hub);
    Ok(())
}

/// The selected library stays: `context.library` and the Home shelf point at it,
/// and the API cannot rebuild them while another view covers Home.
pub(super) fn remove(
    request: &proto::RemoveLibraryRequest,
    hub: &Hub,
    settings: &mut Settings,
) -> Result<(), ConnectError> {
    let index = resolve(settings, request.index, &request.path_key)?;
    if settings.libraries.len() == 1 {
        return Err(ConnectError::failed_precondition(
            "cannot remove the last library",
        ));
    }
    if settings.selected_library == index {
        return Err(ConnectError::failed_precondition(
            "cannot remove the selected library",
        ));
    }
    settings.libraries.remove(index);
    if settings.selected_library > index {
        settings.selected_library -= 1;
    }
    rows::libraries_changed(hub);
    Ok(())
}
