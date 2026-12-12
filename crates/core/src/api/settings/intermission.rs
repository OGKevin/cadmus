//! Intermission image and fill-color wire forms.

use crate::api::proto;
use crate::document::file_extension::FileExtension;
use crate::settings::IntermissionDisplay;
use buffa::EnumValue;
use connectrpc::ConnectError;
use std::path::Path;

pub(super) fn image_message(display: &IntermissionDisplay) -> proto::IntermissionImage {
    let builtin = |image| {
        Some(proto::intermission_image::Image::Builtin(EnumValue::from(
            image,
        )))
    };
    let image = match display {
        IntermissionDisplay::Logo => builtin(proto::BuiltinImage::Logo),
        IntermissionDisplay::Cover => builtin(proto::BuiltinImage::Cover),
        IntermissionDisplay::Calendar => builtin(proto::BuiltinImage::Calendar),
        IntermissionDisplay::Blank => builtin(proto::BuiltinImage::Blank),
        IntermissionDisplay::BlankInverted => builtin(proto::BuiltinImage::BlankInverted),
        IntermissionDisplay::Image(path) => Some(proto::intermission_image::Image::Path(
            path.to_string_lossy().into_owned(),
        )),
    };
    proto::IntermissionImage {
        image,
        ..Default::default()
    }
}

/// Requires an existing file with a still-image suffix.
pub(super) async fn require_still_image(path: &Path) -> Result<(), ConnectError> {
    let is_still_image = path
        .extension()
        .and_then(|ext| ext.to_str())
        .and_then(|suffix| suffix.to_ascii_lowercase().parse::<FileExtension>().ok())
        .is_some_and(FileExtension::is_still_image);
    let is_file = is_still_image
        && tokio::fs::metadata(path)
            .await
            .is_ok_and(|meta| meta.is_file());
    if is_file {
        Ok(())
    } else {
        Err(ConnectError::invalid_argument("path is not an image"))
    }
}
