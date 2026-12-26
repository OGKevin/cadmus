//! Transient-request retries with exponential backoff and `Retry-After` honouring.
//!
//! Middleware retries cover transport failures and retryable statuses after
//! response headers arrive (`send()`). Mid-body read failures on chunked
//! downloads are recovered by [`super::Client::download`], which re-requests
//! the range.

use anyhow::anyhow;
use http::Extensions;
use reqwest::{Method, Request, Response};
use reqwest_middleware::{ClientBuilder, ClientWithMiddleware, Error, Middleware, Next, Result};
use reqwest_retry::policies::ExponentialBackoff;
use reqwest_retry::{
    Jitter, RetryDecision, RetryError, RetryPolicy, Retryable, RetryableStrategy,
    default_on_request_failure, default_on_request_success,
};
use std::time::{Duration, SystemTime};

use super::RETRY_BACKOFFS;
use super::cancel::RequestCancel;

/// Returned when a [`RequestCancel`] fires before another attempt or during
/// backoff.
#[derive(Debug)]
pub(super) struct RequestCancelled;

impl std::fmt::Display for RequestCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HTTP request cancelled")
    }
}

impl std::error::Error for RequestCancelled {}

fn request_cancelled(extensions: &Extensions) -> bool {
    extensions
        .get::<RequestCancel>()
        .is_some_and(RequestCancel::is_cancelled)
}

fn cancelled_error() -> Error {
    Error::Middleware(anyhow::Error::new(RequestCancelled))
}

/// Sleeps `duration`, returning an error if cancellation is requested first.
///
/// [`RequestCancel::cancelled`] resolves on a wakeup, so this is a `select!`
/// rather than a poll loop. A committed request, or one with no cancel
/// attached, simply sleeps.
async fn sleep_unless_cancelled(duration: Duration, extensions: &Extensions) -> Result<()> {
    let Some(cancel) = extensions.get::<RequestCancel>() else {
        tokio::time::sleep(duration).await;
        return Ok(());
    };
    tokio::select! {
        () = tokio::time::sleep(duration) => Ok(()),
        () = cancel.cancelled() => Err(cancelled_error()),
    }
}

pub(super) fn retry_policy() -> ExponentialBackoff {
    ExponentialBackoff::builder()
        .retry_bounds(Duration::from_secs(1), Duration::from_secs(20))
        .jitter(Jitter::None)
        .base(2)
        .build_with_max_retries({
            const {
                assert!(
                    RETRY_BACKOFFS <= u32::MAX as usize,
                    "RETRY_BACKOFFS must fit u32"
                )
            };
            RETRY_BACKOFFS as u32
        })
}

pub(super) fn client_with_retry(raw: reqwest::Client) -> ClientWithMiddleware {
    attach_request_spans(
        ClientBuilder::new(raw).with(RetryTransientWithRetryAfter::new(retry_policy())),
    )
    .build()
}

fn attach_request_spans(builder: ClientBuilder) -> ClientBuilder {
    #[cfg(feature = "tracing")]
    {
        builder.with(reqwest_tracing::TracingMiddleware::default())
    }
    #[cfg(not(feature = "tracing"))]
    {
        builder
    }
}

/// The longest `Retry-After` the client waits for by itself. A response that
/// asks for more goes to the caller at once: asking again earlier would ignore
/// the server, and waiting longer would stall the caller.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(20);

/// Parses a `Retry-After` header value as delay-seconds (HTTP-date forms are
/// ignored and treated as absent).
pub(super) fn retry_after_delay(response: &Response) -> Option<Duration> {
    let raw = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?;
    let secs: u64 = raw.trim().parse().ok()?;
    Some(Duration::from_secs(secs))
}

/// The wait a response asks for when it is longer than the client waits by
/// itself.
pub(super) fn long_retry_after(response: &Response) -> Option<Duration> {
    retry_after_delay(response).filter(|after| *after > MAX_RETRY_AFTER)
}

/// How long to wait before the next attempt, or `None` when the current result
/// goes to the caller.
fn retry_wait(decision: RetryDecision, retry_after: Option<Duration>) -> Option<Duration> {
    let RetryDecision::Retry { execute_after } = decision else {
        return None;
    };
    let policy_delay = execute_after
        .duration_since(SystemTime::now())
        .unwrap_or_default();
    match retry_after {
        Some(after) if after > MAX_RETRY_AFTER => None,
        Some(after) => Some(policy_delay.max(after)),
        None => Some(policy_delay),
    }
}

struct DefaultStrategy;

impl RetryableStrategy for DefaultStrategy {
    fn handle(&self, res: &Result<Response>) -> Option<Retryable> {
        match res {
            Ok(success) => default_on_request_success(success),
            Err(error) => default_on_request_failure(error),
        }
    }
}

/// Like [`reqwest_retry::RetryTransientMiddleware`], but sleeps at least as long
/// as a successful response's short `Retry-After` (e.g. HTTP 429); a response
/// asking for longer than [`MAX_RETRY_AFTER`] is returned to the caller.
struct RetryTransientWithRetryAfter<T> {
    retry_policy: T,
    strategy: DefaultStrategy,
}

impl<T: RetryPolicy + Send + Sync> RetryTransientWithRetryAfter<T> {
    fn new(retry_policy: T) -> Self {
        Self {
            retry_policy,
            strategy: DefaultStrategy,
        }
    }
}

#[async_trait::async_trait]
impl<T> Middleware for RetryTransientWithRetryAfter<T>
where
    T: RetryPolicy + Send + Sync + 'static,
{
    async fn handle(
        &self,
        req: Request,
        extensions: &mut Extensions,
        next: Next<'_>,
    ) -> Result<Response> {
        let mut n_past_retries = 0;
        let start_time = SystemTime::now();
        loop {
            if request_cancelled(extensions) {
                return Err(cancelled_error());
            }
            let duplicate_request = req.try_clone().ok_or_else(|| {
                Error::Middleware(anyhow!(
                    "Request object is not cloneable. Are you passing a streaming body?"
                ))
            })?;

            let result = next.clone().run(duplicate_request, extensions).await;

            if let Some(Retryable::Transient) = self.strategy.handle(&result) {
                let idempotent = matches!(req.method(), &Method::GET | &Method::HEAD);
                if !idempotent {
                    break if n_past_retries > 0 {
                        result.map_err(|err| {
                            Error::Middleware(
                                RetryError::WithRetries {
                                    retries: n_past_retries,
                                    err,
                                }
                                .into(),
                            )
                        })
                    } else {
                        result.map_err(|err| Error::Middleware(RetryError::Error(err).into()))
                    };
                }
                let retry_after = result.as_ref().ok().and_then(retry_after_delay);
                let retry_decision = self.retry_policy.should_retry(start_time, n_past_retries);
                if let Some(duration) = retry_wait(retry_decision, retry_after) {
                    tracing::debug!(
                        n_past_retries,
                        ?duration,
                        ?retry_after,
                        "Retrying transient HTTP failure"
                    );
                    sleep_unless_cancelled(duration, extensions).await?;
                    n_past_retries += 1;
                    continue;
                }
            }

            break if n_past_retries > 0 {
                result.map_err(|err| {
                    Error::Middleware(
                        RetryError::WithRetries {
                            retries: n_past_retries,
                            err,
                        }
                        .into(),
                    )
                })
            } else {
                result.map_err(|err| Error::Middleware(RetryError::Error(err).into()))
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::StatusCode;

    #[test]
    fn retry_policy_allows_two_backoffs() {
        let policy = retry_policy();
        let start = SystemTime::now();
        assert!(matches!(
            policy.should_retry(start, 0),
            RetryDecision::Retry { .. }
        ));
        assert!(matches!(
            policy.should_retry(start, 1),
            RetryDecision::Retry { .. }
        ));
        assert!(matches!(
            policy.should_retry(start, 2),
            RetryDecision::DoNotRetry
        ));
    }

    #[test]
    fn retry_after_parses_delay_seconds() {
        let response = Response::from(
            http::Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .header(reqwest::header::RETRY_AFTER, "5")
                .body("")
                .unwrap(),
        );
        assert_eq!(retry_after_delay(&response), Some(Duration::from_secs(5)));
    }

    #[test]
    fn retry_waits_for_a_short_retry_after_and_gives_up_on_a_long_one() {
        let retry = || RetryDecision::Retry {
            execute_after: SystemTime::now(),
        };
        let short = Duration::from_secs(5);

        assert_eq!(retry_wait(retry(), Some(short)), Some(short));
        assert_eq!(
            retry_wait(retry(), Some(MAX_RETRY_AFTER)),
            Some(MAX_RETRY_AFTER)
        );
        assert_eq!(
            retry_wait(retry(), Some(MAX_RETRY_AFTER + Duration::from_secs(1))),
            None
        );
        assert!(retry_wait(retry(), None).is_some());
        assert_eq!(retry_wait(RetryDecision::DoNotRetry, Some(short)), None);
    }

    #[test]
    fn retry_after_ignores_http_date() {
        let response = Response::from(
            http::Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .header(
                    reqwest::header::RETRY_AFTER,
                    "Wed, 21 Oct 2015 07:28:00 GMT",
                )
                .body("")
                .unwrap(),
        );
        assert_eq!(retry_after_delay(&response), None);
    }
}
