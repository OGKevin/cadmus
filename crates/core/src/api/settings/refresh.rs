//! Refresh-rate values and per-file-type overrides.

use super::convert::file_extension;
use super::rows;
use crate::api::proto;
use crate::document::file_extension::FileExtension;
use crate::settings::{RefreshRatePair, Settings};
use crate::view::Hub;
use crate::view::settings_editor::SettingIdentity;
use connectrpc::ConnectError;

pub(super) fn refresh_rate_u8(value: u32) -> Result<u8, ConnectError> {
    u8::try_from(value)
        .map_err(|_| ConnectError::invalid_argument("refresh rate must be between 0 and 255"))
}

pub(super) fn apply_global(settings: &mut Settings, regular: Option<u8>, inverted: Option<u8>) {
    let global = &mut settings.reader.refresh_rate.global;
    if let Some(regular) = regular {
        global.regular = regular;
    }
    if let Some(inverted) = inverted {
        global.inverted = inverted;
    }
}

pub(super) fn set_override(
    request: &proto::SetRefreshRateOverrideRequest,
    hub: &Hub,
    settings: &mut Settings,
) -> Result<(), ConnectError> {
    let extension = file_extension(request.extension)?;
    let pair = RefreshRatePair {
        regular: refresh_rate_u8(request.regular)?,
        inverted: refresh_rate_u8(request.inverted)?,
    };
    let value = format!("{} / {}", pair.regular, pair.inverted);
    settings.reader.refresh_rate.by_kind.insert(extension, pair);
    notify(extension, value, hub);
    Ok(())
}

/// Removing an override that does not exist succeeds.
pub(super) fn remove_override(
    request: &proto::RemoveRefreshRateOverrideRequest,
    hub: &Hub,
    settings: &mut Settings,
) -> Result<(), ConnectError> {
    let extension = file_extension(request.extension)?;
    settings.reader.refresh_rate.by_kind.remove(&extension);
    notify(extension, "0 / 0".to_owned(), hub);
    Ok(())
}

fn notify(extension: FileExtension, value: String, hub: &Hub) {
    rows::notify(
        SettingIdentity::RefreshRateByKind(extension.as_str().to_owned()),
        value,
        hub,
    );
    rows::refresh_rates_changed(hub);
}
