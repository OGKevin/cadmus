//! GitHub API client and device flow authentication.
//!
//! This module provides:
//! - [`GithubClient`] — GitHub REST and device-flow calls through `octocrab` on
//!   the shared HTTP client
//! - [`device_flow`] — device-flow authentication and debug-build
//!   [`device_flow::token_from_env`] resolution
//! - [`token_store`] — saved sign-in persistence via [`token_store::TokenStore`]
//! - [`migrations`] — one-time runtime migration importing the legacy GitHub
//!   token file into the database
//! - Shared types used by both the client and callers

pub(crate) mod builds;
mod client;
pub mod device_flow;
mod migrations;
#[cfg(test)]
pub(crate) mod test_support;
pub mod token_store;
mod transport;
pub(crate) mod types;

/// GitHub repository the device installs Builds and releases from.
pub(crate) const REPOSITORY: &str = "ogkevin/cadmus";

pub use crate::http::CLIENT_TIMEOUT_SECS;
pub use client::GithubClient;
pub use client::GithubRequestError;
pub use client::REQUIRED_SCOPES;
pub(crate) use client::{ApiCallError, ApiStatusError};
pub use types::{
    DeviceCodeResponse, GithubError, OtaProgress, ScopeError, TokenPollResult, VerifyScopesError,
};
