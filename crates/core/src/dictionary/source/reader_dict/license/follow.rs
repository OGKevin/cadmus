//! Background checks while a Purchase or Restore is pending.

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::{LicenseError, ReaderDictLicense};
use crate::runtime::Job;

pub(super) fn spawn(service: &ReaderDictLicense) -> Job<()> {
    let service = service.clone();
    Job::spawn(move |cancel| async move {
        run(service, cancel).await;
    })
}

async fn run(service: ReaderDictLicense, cancel: CancellationToken) {
    loop {
        if cancel.is_cancelled() {
            break;
        }
        let pending = match service.inner.store.requests().await {
            Ok(requests) => !requests.is_empty(),
            Err(error) => {
                warn(&error, "license requests could not be read");
                if !wait_or_cancel(&cancel, service.check_interval()).await {
                    break;
                }
                continue;
            }
        };
        if !pending {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = service.inner.wake.notified() => {}
            }
            continue;
        }

        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            result = service.check() => result,
        };
        let mut wait = service.check_interval();
        match result {
            Ok(()) => {}
            Err(LicenseError::RateLimited(rate_wait)) => {
                wait = wait.max(rate_wait);
            }
            Err(error) => {
                warn(&error, "license check failed");
            }
        }

        let still_pending = match service.inner.store.requests().await {
            Ok(requests) => !requests.is_empty(),
            Err(error) => {
                warn(&error, "license requests could not be read");
                true
            }
        };
        if !still_pending {
            continue;
        }
        if !wait_or_cancel(&cancel, wait).await {
            break;
        }
    }
}

async fn wait_or_cancel(cancel: &CancellationToken, duration: Duration) -> bool {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => false,
        _ = tokio::time::sleep(duration) => true,
    }
}

fn warn(error: &LicenseError, message: &'static str) {
    let reason = match error {
        LicenseError::NotSold => "not_sold",
        LicenseError::NotFound => "not_found",
        LicenseError::Catalogue(_) => "catalogue",
        LicenseError::Rejected => "rejected",
        LicenseError::AlreadyActive => "already_active",
        LicenseError::RateLimited(_) => "rate_limited",
        LicenseError::UnsafeAddress => "unsafe_address",
        LicenseError::EncryptionUnavailable => "encryption_unavailable",
        LicenseError::Network(_) => "network",
        LicenseError::Service(_) => "service",
        LicenseError::Storage(_) => "storage",
    };
    tracing::warn!(reason, "{}", message);
}
