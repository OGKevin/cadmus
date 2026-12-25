//! HTTP client configured for the Cadmus application.

/// User agent identifying Cadmus to remote servers.
pub(crate) const USER_AGENT: &str = concat!("github.com/OGKevin/cadmus/", env!("GIT_VERSION"));

/// Builds the application HTTP client trusting bundled certificates.
///
/// Kobo devices have no system certificate store, so the certificates are
/// compiled into the binary.
pub fn client() -> Result<cadmus_http::Client, cadmus_http::HttpError> {
    cadmus_http::Client::new(USER_AGENT, cadmus_http::TrustRoots::Bundled)
}
