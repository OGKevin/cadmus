//! Typed settings RPCs. Every RPC drains on the main loop.

mod convert;
mod document;
mod intermission;
mod libraries;
mod refresh;
mod rows;
mod update;

#[cfg(test)]
pub(crate) use rows::kinds as editor_rows;

use super::handler::{PublicRpc, ask};
use crate::device::{AppContext, DeviceRuntime};
use crate::view::{Bus, Hub};
use cadmus_api_proto::cadmus::api::shared::v1::{
    AddLibraryRequest, GetSettingsRequest, RemoveLibraryRequest, RemoveRefreshRateOverrideRequest,
    SetIntermissionImageRequest, SetRefreshRateOverrideRequest, Settings, SettingsDocument,
    UpdateLibraryRequest, UpdateSettingsRequest,
};
use connectrpc::{ConnectError, Encodable, RequestContext, ServiceRequest, ServiceResult};
use tokio::sync::oneshot;

type Reply = oneshot::Sender<Result<SettingsDocument, ConnectError>>;

/// Settings work a listener asks the main loop to do.
pub(super) enum Command {
    Get {
        reply: Reply,
    },
    Update {
        request: Box<UpdateSettingsRequest>,
        reply: Reply,
    },
    AddLibrary {
        request: AddLibraryRequest,
        reply: Reply,
    },
    UpdateLibrary {
        request: UpdateLibraryRequest,
        reply: Reply,
    },
    RemoveLibrary {
        request: RemoveLibraryRequest,
        reply: Reply,
    },
    SetIntermissionImage {
        request: SetIntermissionImageRequest,
        reply: Reply,
    },
    SetRefreshRateOverride {
        request: SetRefreshRateOverrideRequest,
        reply: Reply,
    },
    RemoveRefreshRateOverride {
        request: RemoveRefreshRateOverrideRequest,
        reply: Reply,
    },
}

impl Command {
    /// True when the caller stopped waiting for the reply.
    pub(super) fn reply_is_closed(&self) -> bool {
        match self {
            Command::Get { reply }
            | Command::Update { reply, .. }
            | Command::AddLibrary { reply, .. }
            | Command::UpdateLibrary { reply, .. }
            | Command::RemoveLibrary { reply, .. }
            | Command::SetIntermissionImage { reply, .. }
            | Command::SetRefreshRateOverride { reply, .. }
            | Command::RemoveRefreshRateOverride { reply, .. } => reply.is_closed(),
        }
    }
}

/// Why mutating RPCs fail while the device storage is shared over USB.
const STORAGE_SHARED: &str = "device storage is shared over USB";

/// Connected clients get this instead of a settings write during USB share.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
fn unavailable_shared() -> ConnectError {
    ConnectError::unavailable(STORAGE_SHARED)
}

/// Saves and reads back the document after a write.
///
/// A write can fail after some settings already changed (the soft-suspend
/// backend refusing the autosleep mode), so the settings are saved whenever
/// storage is not shared, and the error is returned afterwards.
async fn finish(
    result: Result<(), ConnectError>,
    context: &AppContext,
    runtime: &DeviceRuntime<'_>,
) -> Result<SettingsDocument, ConnectError> {
    if !context.shared {
        save(context, runtime).await;
    }
    result?;
    Ok(document::read(context).await)
}

/// Drain one settings command on the main loop.
///
/// USB mass storage unmounts `/mnt/onboard`, so a settings write would land on
/// the rootfs mountpoint; mutating commands fail while the storage is shared.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn handle(
    command: Command,
    hub: &Hub,
    bus: &mut Bus,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) {
    match command {
        Command::Get { reply } => {
            let _ = reply.send(Ok(document::read(context).await));
        }
        Command::Update { request, reply } => {
            let result = if context.shared {
                Err(unavailable_shared())
            } else {
                update::update(*request, hub, bus, context).await
            };
            let _ = reply.send(finish(result, context, runtime).await);
        }
        Command::AddLibrary { request, reply } => {
            let result = if context.shared {
                Err(unavailable_shared())
            } else {
                libraries::add(&request, hub, &mut context.settings)
            };
            let _ = reply.send(finish(result, context, runtime).await);
        }
        Command::UpdateLibrary { request, reply } => {
            let result = if context.shared {
                Err(unavailable_shared())
            } else {
                libraries::update(&request, hub, &mut context.settings)
            };
            let _ = reply.send(finish(result, context, runtime).await);
        }
        Command::RemoveLibrary { request, reply } => {
            let result = if context.shared {
                Err(unavailable_shared())
            } else {
                libraries::remove(&request, hub, &mut context.settings)
            };
            let _ = reply.send(finish(result, context, runtime).await);
        }
        Command::SetIntermissionImage { request, reply } => {
            let result = if context.shared {
                Err(unavailable_shared())
            } else {
                update::set_intermission_image(request, hub, bus, context).await
            };
            let _ = reply.send(finish(result, context, runtime).await);
        }
        Command::SetRefreshRateOverride { request, reply } => {
            let result = if context.shared {
                Err(unavailable_shared())
            } else {
                refresh::set_override(&request, hub, &mut context.settings)
            };
            let _ = reply.send(finish(result, context, runtime).await);
        }
        Command::RemoveRefreshRateOverride { request, reply } => {
            let result = if context.shared {
                Err(unavailable_shared())
            } else {
                refresh::remove_override(&request, hub, &mut context.settings)
            };
            let _ = reply.send(finish(result, context, runtime).await);
        }
    }
}

impl Settings for PublicRpc {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_settings<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GetSettingsRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SettingsDocument> + Send + use<'a>>> + Send
    {
        let _ = request.to_owned_message();
        let tx = self.tx.clone();
        let hub = self.hub.clone();
        let inhibitor = std::sync::Arc::clone(&self.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Settings(Command::Get { reply })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn update_settings<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, UpdateSettingsRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SettingsDocument> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        let tx = self.tx.clone();
        let hub = self.hub.clone();
        let inhibitor = std::sync::Arc::clone(&self.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Settings(Command::Update {
                    request: Box::new(request),
                    reply,
                })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn add_library<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, AddLibraryRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SettingsDocument> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        let tx = self.tx.clone();
        let hub = self.hub.clone();
        let inhibitor = std::sync::Arc::clone(&self.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Settings(Command::AddLibrary { request, reply })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn update_library<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, UpdateLibraryRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SettingsDocument> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        let tx = self.tx.clone();
        let hub = self.hub.clone();
        let inhibitor = std::sync::Arc::clone(&self.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Settings(Command::UpdateLibrary { request, reply })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn remove_library<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, RemoveLibraryRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SettingsDocument> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        let tx = self.tx.clone();
        let hub = self.hub.clone();
        let inhibitor = std::sync::Arc::clone(&self.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Settings(Command::RemoveLibrary { request, reply })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn set_intermission_image<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, SetIntermissionImageRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SettingsDocument> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        let tx = self.tx.clone();
        let hub = self.hub.clone();
        let inhibitor = std::sync::Arc::clone(&self.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Settings(Command::SetIntermissionImage { request, reply })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn set_refresh_rate_override<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, SetRefreshRateOverrideRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SettingsDocument> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        let tx = self.tx.clone();
        let hub = self.hub.clone();
        let inhibitor = std::sync::Arc::clone(&self.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Settings(Command::SetRefreshRateOverride { request, reply })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn remove_refresh_rate_override<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, RemoveRefreshRateOverrideRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SettingsDocument> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        let tx = self.tx.clone();
        let hub = self.hub.clone();
        let inhibitor = std::sync::Arc::clone(&self.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Settings(Command::RemoveRefreshRateOverride { request, reply })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }
}

/// Writes settings after an API change. Missing manager is a no-op.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn save(context: &AppContext, runtime: &DeviceRuntime<'_>) {
    let Some(manager) = runtime.settings_manager else {
        return;
    };
    if let Err(error) = manager.save(&context.settings).await {
        tracing::error!(error = %error, "api settings save failed");
    }
}
