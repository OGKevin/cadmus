//! Always-on loopback listener. Shares the HTTP accept loop with the public API.
//!
//! Serves only `cadmus.api.internal.v1`. Status, settings and files stay on the
//! public companion listener.

use super::{ApiSession, JOIN_TIMEOUT, serve};
use crate::device::AppContext;
use crate::runtime::Job;
use crate::view::Hub;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// Adds the loopback-only `cadmus.api.internal.v1` services to the shared
/// router.
fn register() -> serve::Register {
    Box::new(|_shared, router| super::internal_rpc::register(router))
}

/// Loopback listen address.
///
/// The port is fixed because this listener is never advertised: mDNS cannot
/// scope a record to loopback, so port 0 would leave on-device callers with no
/// way to find it. Tests bind port 0 so parallel suites do not collide.
const BIND: SocketAddr = SocketAddr::new(
    IpAddr::V4(Ipv4Addr::LOCALHOST),
    if cfg!(test) { 0 } else { 8474 },
);

/// Start the private listener if it is not already running.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn start(hub: &Hub, context: &mut AppContext) {
    if context.api.private.is_some() {
        return;
    }
    let listener = match serve::bind(BIND).await {
        Ok(listener) => listener,
        Err(error) => {
            tracing::warn!(error = %error, "private api did not bind");
            return;
        }
    };
    let local_addr = match listener.local_addr() {
        Ok(addr) => addr,
        Err(error) => {
            tracing::warn!(error = %error, "private api address unavailable");
            return;
        }
    };
    let tx = context.api.sender();
    let hub_for_job = hub.clone();
    let inhibitor = std::sync::Arc::clone(&context.inhibitor);
    let file_root = super::file_root(context);
    let auth_failures = std::sync::Arc::clone(&context.api.auth_failures);
    let job = Job::spawn(move |cancel| async move {
        serve::listen(
            cancel,
            listener,
            serve::ListenConfig {
                token: None,
                locale: cadmus_api_proto::cadmus::api::shared::v1::Locale::LOCALE_EN,
                site_root: None,
                scope: serve::Scope::Internal,
                file_root,
                auth_failures,
                register: register(),
            },
            tx,
            hub_for_job,
            inhibitor,
        )
        .await;
    });
    context.api.private = Some(job);
    #[cfg(test)]
    {
        context.api.private_addr = Some(local_addr);
    }
    tracing::info!(port = local_addr.port(), "private api listening");
}

/// Cancel the private job, then join it.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn stop(session: &mut ApiSession) {
    if let Some(job) = session.private.take() {
        job.cancel();
        let _ = job.join(JOIN_TIMEOUT).await;
    }
    #[cfg(test)]
    {
        session.private_addr = None;
    }
}
