//! GitHub Releases API helpers.
//!
//! Fetches release metadata and downloads release assets through the shared
//! `cadmus-http` client. Requests retry transient failures, interrupted
//! downloads resume from the last byte received, and HTTPS connections trust
//! the host system's certificates.
//!
//! Release assets are staged next to their destination, checked against the
//! SHA-256 digest GitHub publishes, and only then renamed to the final path.
//! The `digest` field in the GitHub API response has the format
//! `sha256:<hex>`; [`Asset::sha256`] strips the prefix for [`download_asset`].
//!
//! ## Authentication
//!
//! Requests send the `cargo-xtask/cadmus` user agent. Release lookups also send
//! an `Authorization: Bearer` header when `GH_TOKEN` or `GITHUB_TOKEN` is
//! present in the environment. This avoids 403 rate-limit errors in GitHub
//! Actions where a token is always available. Asset downloads never send the
//! token: the assets are public and their URL comes from the API response.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use cadmus_http::{Client, RequestBuilder, TrustRoots};
use nix::errno::Errno;
use nix::sys::signal::kill;
use nix::unistd::Pid;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const GITHUB_API_BASE: &str = "https://api.github.com";

fn auth_token() -> Option<String> {
    std::env::var("GH_TOKEN")
        .ok()
        .or_else(|| std::env::var("GITHUB_TOKEN").ok())
}

fn get(client: &Client, url: &str) -> RequestBuilder {
    let request = client.get(url);
    match auth_token() {
        Some(token) => request.bearer_auth(token),
        None => request,
    }
}

fn client() -> Result<Client> {
    Client::new("cargo-xtask/cadmus", TrustRoots::System).context("failed to build HTTP client")
}

/// A single asset from a GitHub release.
#[derive(Debug, Deserialize)]
pub struct Asset {
    /// The direct download URL.
    pub browser_download_url: String,
    /// The asset filename.
    pub name: String,
    /// The size of the asset in bytes, as reported by GitHub.
    pub size: u64,
    /// The digest in `sha256:<hex>` format, if provided by GitHub.
    pub digest: Option<String>,
}

impl Asset {
    /// Returns the SHA-256 hex digest, stripping the `sha256:` prefix.
    ///
    /// Returns `None` if the `digest` field is absent or has an unexpected
    /// format.
    pub fn sha256(&self) -> Option<&str> {
        self.digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
    }
}

/// The subset of a GitHub release response that we need.
#[derive(Debug, Deserialize)]
struct Release {
    assets: Vec<Asset>,
}

/// Fetches the named asset from a GitHub release.
///
/// `repo` must be in `owner/name` format (e.g. `"pgaskin/NickelMenu"`).
/// `tag` must include the `v` prefix if the release uses one (e.g. `"v0.6.0"`).
///
/// # Errors
///
/// Returns an error if the HTTP request fails, the response cannot be parsed,
/// or no asset with the given name exists in the release.
pub async fn fetch_release_asset(repo: &str, tag: &str, asset_name: &str) -> Result<Asset> {
    fetch_release_asset_from(GITHUB_API_BASE, repo, tag, asset_name).await
}

async fn fetch_release_asset_from(
    api_base: &str,
    repo: &str,
    tag: &str,
    asset_name: &str,
) -> Result<Asset> {
    let url = format!("{api_base}/repos/{repo}/releases/tags/{tag}");
    fetch_release_from_url(&url)
        .await?
        .assets
        .into_iter()
        .find(|a| a.name == asset_name)
        .with_context(|| format!("asset '{asset_name}' not found in release {tag} of {repo}"))
}

/// Downloads a release asset to `dest`.
///
/// The asset is downloaded to a temporary file next to `dest`, checked against
/// the published SHA-256 digest when present, and renamed to `dest` only after
/// the check passes. A failed download or digest check removes the temporary
/// file and leaves `dest` untouched. Temporary files that an earlier, killed run
/// left for the same `dest` are removed first.
///
/// # Errors
///
/// Returns an error naming the asset if the download, checksum check, or rename
/// fails.
pub async fn download_asset(asset: &Asset, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.with_context(|| {
            format!(
                "failed to create parent directory for {} while downloading asset '{}'",
                dest.display(),
                asset.name
            )
        })?;
    }

    remove_abandoned_downloads(dest).await;

    let temp = temporary_path(dest);
    let mut unpublished = cadmus_fs::RemovePathOnDrop::file(temp.clone());

    let result: Result<()> = async {
        let client =
            client().with_context(|| format!("failed to download asset '{}'", asset.name))?;

        client
            .download(
                &asset.browser_download_url,
                Some(asset.size),
                &temp,
                |url| client.get(url),
                &mut |_, _| {},
                None,
            )
            .await
            .with_context(|| {
                format!(
                    "failed to download asset '{}' from {}",
                    asset.name, asset.browser_download_url
                )
            })?;

        verify_sha256(&temp, asset).await?;

        tokio::fs::rename(&temp, dest).await.with_context(|| {
            format!(
                "failed to move asset '{}' from {} to {}",
                asset.name,
                temp.display(),
                dest.display()
            )
        })?;

        Ok(())
    }
    .await;

    match result {
        Ok(()) => {
            unpublished.disarm();
            Ok(())
        }
        Err(error) => {
            unpublished.remove_if_armed().await;
            Err(error)
        }
    }
}

fn temporary_path(dest: &Path) -> PathBuf {
    let mut file_name = dest
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    file_name.push(format!(".{}.part", std::process::id()));
    dest.with_file_name(file_name)
}

/// Removes temporary files that killed runs left next to `dest`.
///
/// Another process may be downloading the same asset, so files whose process is
/// still running are kept. Failures are ignored, as a leftover file does not
/// affect the download.
async fn remove_abandoned_downloads(dest: &Path) {
    let (Some(parent), Some(name)) = (dest.parent(), dest.file_name()) else {
        return;
    };
    let Ok(mut entries) = tokio::fs::read_dir(parent).await else {
        return;
    };
    let prefix = format!("{}.", name.to_string_lossy());
    while let Some(entry) = cadmus_fs::next_dir_entry(&mut entries).await {
        if temporary_file_owner(&entry.file_name().to_string_lossy(), &prefix)
            .is_some_and(|pid| !is_running(pid))
        {
            tokio::fs::remove_file(entry.path()).await.ok();
        }
    }
}

/// Reads the process ID from a [`temporary_path`] name, or from the name of the
/// staging file that [`Client::download`] derives from it.
fn temporary_file_owner(name: &str, prefix: &str) -> Option<Pid> {
    let (pid, suffix) = name.strip_prefix(prefix)?.split_once('.')?;
    if suffix != "part" && !suffix.starts_with("part.") {
        return None;
    }
    let pid = i32::try_from(pid.parse::<u32>().ok()?).ok()?;
    Some(Pid::from_raw(pid))
}

fn is_running(pid: Pid) -> bool {
    kill(pid, None) != Err(Errno::ESRCH)
}

async fn verify_sha256(file: &Path, asset: &Asset) -> Result<()> {
    let Some(expected) = asset.sha256() else {
        eprintln!(
            "Warning: no SHA-256 digest published for asset '{}'; skipping checksum verification.",
            asset.name
        );
        return Ok(());
    };

    let path = file.to_path_buf();
    let expected = expected.to_owned();
    let actual = crate::blocking(move || -> Result<String> {
        let mut file = std::fs::File::open(&path).with_context(|| {
            format!(
                "failed to open {} for checksum verification",
                path.display()
            )
        })?;

        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer).with_context(|| {
                format!(
                    "failed to read {} for checksum verification",
                    path.display()
                )
            })?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }

        let digest = hasher.finalize();
        Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    })
    .await
    .with_context(|| format!("failed to verify checksum of asset '{}'", asset.name))?;

    if actual != expected {
        bail!(
            "SHA-256 checksum mismatch for asset '{}'\n  expected: {expected}\n  got:      {actual}",
            asset.name
        );
    }

    println!("Checksum verified.");

    Ok(())
}

async fn fetch_release_from_url(url: &str) -> Result<Release> {
    let client = client()?;
    let bytes = get(&client, url)
        .send()
        .await
        .with_context(|| format!("HTTP request failed for {url}"))?
        .error_for_status()
        .with_context(|| format!("server returned error status for {url}"))?
        .bytes()
        .await
        .with_context(|| format!("failed to read response body from {url}"))?;

    serde_json::from_slice(&bytes)
        .with_context(|| format!("failed to parse GitHub API response from {url}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    const HEAD_TERMINATOR: &[u8] = b"\r\n\r\n";
    const TEST_TOTAL: u64 = 4096;
    const TEST_FIRST_BODY: u64 = 1500;

    fn sample_release_json(name: &str, digest: Option<&str>) -> String {
        let digest_field = match digest {
            Some(d) => format!(r#", "digest": "{d}""#),
            None => String::new(),
        };
        format!(
            r#"{{
                "assets": [
                    {{
                        "browser_download_url": "https://github.com/example/releases/download/v1.0/{name}",
                        "name": "{name}",
                        "size": 4321{digest_field}
                    }}
                ]
            }}"#
        )
    }

    fn artifact_byte(offset: u64) -> u8 {
        (offset % 251) as u8
    }

    fn artifact_range(start: u64, end: u64) -> Vec<u8> {
        (start..=end).map(artifact_byte).collect()
    }

    fn whole_artifact() -> Vec<u8> {
        (0..TEST_TOTAL).map(artifact_byte).collect()
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    async fn read_request_head(stream: &mut TcpStream) -> Option<String> {
        let mut head = Vec::new();
        let mut buf = [0u8; 1024];
        loop {
            let read = stream.read(&mut buf).await.ok()?;
            if read == 0 {
                return None;
            }
            head.extend_from_slice(&buf[..read]);
            if head
                .windows(HEAD_TERMINATOR.len())
                .any(|window| window == HEAD_TERMINATOR)
            {
                return String::from_utf8(head).ok();
            }
        }
    }

    fn request_range(request: &str) -> Option<(u64, u64)> {
        let rest = request.split("bytes=").nth(1)?;
        let mut parts = rest.split('-');
        let start = parts.next()?.trim().parse().ok()?;
        let end = parts.next()?.split_whitespace().next()?.parse().ok()?;
        Some((start, end))
    }

    async fn write_response(
        stream: &mut TcpStream,
        status: &str,
        content_range: Option<(u64, u64, u64)>,
        declared_len: u64,
        body: &[u8],
    ) {
        let mut head =
            format!("HTTP/1.1 {status}\r\nContent-Length: {declared_len}\r\nConnection: close\r\n");
        if let Some((start, end, total)) = content_range {
            head.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(body).await;
        let _ = stream.flush().await;
    }

    fn spawn_full_artifact_server(
        listener: TcpListener,
        requests: Arc<AtomicUsize>,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let Some(request) = read_request_head(&mut stream).await else {
                    continue;
                };
                assert!(
                    !request.to_lowercase().contains("\r\nauthorization:"),
                    "asset downloads must not send the GitHub token"
                );
                requests.fetch_add(1, Ordering::SeqCst);
                let Some((start, end)) = request_range(&request) else {
                    continue;
                };
                let end = end.min(TEST_TOTAL - 1);
                let body = artifact_range(start, end);
                write_response(
                    &mut stream,
                    "206 Partial Content",
                    Some((start, end, TEST_TOTAL)),
                    body.len() as u64,
                    &body,
                )
                .await;
                let _ = stream.shutdown().await;
            }
        })
    }

    async fn entry_names(dir: &Path) -> Vec<String> {
        let mut names = Vec::new();
        let mut entries = tokio::fs::read_dir(dir).await.unwrap();
        while let Some(entry) = entries.next_entry().await.unwrap() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        names
    }

    #[test]
    fn asset_sha256_strips_prefix() {
        let asset = Asset {
            browser_download_url: String::new(),
            name: String::new(),
            size: 0,
            digest: Some("sha256:deadbeef".to_owned()),
        };
        assert_eq!(asset.sha256(), Some("deadbeef"));
    }

    #[test]
    fn asset_sha256_returns_none_when_absent() {
        let asset = Asset {
            browser_download_url: String::new(),
            name: String::new(),
            size: 0,
            digest: None,
        };
        assert!(asset.sha256().is_none());
    }

    #[test]
    fn asset_sha256_returns_none_for_unexpected_prefix() {
        let asset = Asset {
            browser_download_url: String::new(),
            name: String::new(),
            size: 0,
            digest: Some("md5:deadbeef".to_owned()),
        };
        assert!(asset.sha256().is_none());
    }

    #[test]
    fn release_deserializes_asset_with_digest() {
        let json = sample_release_json("foo.tgz", Some("sha256:abc123"));
        let release: Release = serde_json::from_str(&json).unwrap();
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.assets[0].name, "foo.tgz");
        assert_eq!(release.assets[0].size, 4321);
        assert_eq!(release.assets[0].sha256(), Some("abc123"));
    }

    #[test]
    fn release_deserializes_asset_without_digest() {
        let json = sample_release_json("foo.tgz", None);
        let release: Release = serde_json::from_str(&json).unwrap();
        assert!(release.assets[0].sha256().is_none());
    }

    #[test]
    fn release_deserializes_download_url() {
        let json = sample_release_json("foo.tgz", None);
        let release: Release = serde_json::from_str(&json).unwrap();
        assert!(release.assets[0].browser_download_url.contains("foo.tgz"));
    }

    #[test]
    fn release_deserializes_empty_assets() {
        let json = r#"{"assets": []}"#;
        let release: Release = serde_json::from_str(json).unwrap();
        assert!(release.assets.is_empty());
    }

    #[tokio::test]
    async fn release_lookup_retries_transient_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let server_requests = Arc::clone(&requests);
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let Some(request) = read_request_head(&mut stream).await else {
                    continue;
                };
                assert!(
                    request.starts_with("GET /repos/example/repo/releases/tags/v1 "),
                    "unexpected request: {request}"
                );
                let index = server_requests.fetch_add(1, Ordering::SeqCst);
                if index == 0 {
                    write_response(&mut stream, "503 Service Unavailable", None, 0, &[]).await;
                } else {
                    let json = sample_release_json("foo.tgz", Some("sha256:abc123"));
                    write_response(
                        &mut stream,
                        "200 OK",
                        None,
                        json.len() as u64,
                        json.as_bytes(),
                    )
                    .await;
                }
                let _ = stream.shutdown().await;
            }
        });

        let asset = fetch_release_asset_from(&base, "example/repo", "v1", "foo.tgz")
            .await
            .expect("lookup should retry the 503 and succeed");
        server.abort();

        assert_eq!(asset.name, "foo.tgz");
        assert_eq!(asset.size, 4321);
        assert_eq!(asset.sha256(), Some("abc123"));
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn release_lookup_does_not_retry_not_found() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let server_requests = Arc::clone(&requests);
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let Some(_request) = read_request_head(&mut stream).await else {
                    continue;
                };
                server_requests.fetch_add(1, Ordering::SeqCst);
                write_response(&mut stream, "404 Not Found", None, 0, &[]).await;
                let _ = stream.shutdown().await;
            }
        });

        let result = fetch_release_asset_from(&base, "example/repo", "v1", "missing.tgz").await;
        server.abort();

        let error = result.expect_err("a 404 must fail the lookup");
        assert!(
            error.to_string().contains("server returned error status"),
            "unexpected error: {error:#}"
        );
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn download_resumes_after_body_drop() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let server_ranges = Arc::clone(&ranges);
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let Some(request) = read_request_head(&mut stream).await else {
                    continue;
                };
                let Some((start, end)) = request_range(&request) else {
                    continue;
                };
                let (index, end) = {
                    let mut ranges = server_ranges.lock().unwrap();
                    let index = ranges.len();
                    ranges.push((start, end));
                    (index, end.min(TEST_TOTAL - 1))
                };
                if index == 0 {
                    let body = artifact_range(0, TEST_FIRST_BODY - 1);
                    write_response(
                        &mut stream,
                        "206 Partial Content",
                        Some((0, TEST_TOTAL - 1, TEST_TOTAL)),
                        TEST_TOTAL,
                        &body,
                    )
                    .await;
                } else {
                    let body = artifact_range(start, end);
                    write_response(
                        &mut stream,
                        "206 Partial Content",
                        Some((start, end, TEST_TOTAL)),
                        body.len() as u64,
                        &body,
                    )
                    .await;
                }
                let _ = stream.shutdown().await;
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("artifact.bin");
        let asset = Asset {
            browser_download_url: format!("{base}/artifact.bin"),
            name: "artifact.bin".to_owned(),
            size: TEST_TOTAL,
            digest: None,
        };

        download_asset(&asset, &dest)
            .await
            .expect("download should resume after the dropped body");
        server.abort();

        let ranges = ranges.lock().unwrap().clone();
        assert!(ranges.len() >= 2, "expected a resumed request: {ranges:?}");
        assert_eq!(ranges[0], (0, TEST_TOTAL - 1));
        assert_eq!(
            ranges[1].0, TEST_FIRST_BODY,
            "resume must start at the first missing byte"
        );
        assert_eq!(tokio::fs::read(&dest).await.unwrap(), whole_artifact());
        assert_eq!(
            entry_names(dir.path()).await,
            vec!["artifact.bin".to_owned()]
        );
    }

    #[tokio::test]
    async fn download_fails_when_every_body_is_dropped() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let Some(request) = read_request_head(&mut stream).await else {
                    continue;
                };
                let Some((start, end)) = request_range(&request) else {
                    continue;
                };
                let end = end.min(TEST_TOTAL - 1);
                write_response(
                    &mut stream,
                    "206 Partial Content",
                    Some((start, end, TEST_TOTAL)),
                    end - start + 1,
                    &[],
                )
                .await;
                let _ = stream.shutdown().await;
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("artifact.bin");
        let asset = Asset {
            browser_download_url: format!("{base}/artifact.bin"),
            name: "broken-artifact.bin".to_owned(),
            size: TEST_TOTAL,
            digest: None,
        };

        let error = download_asset(&asset, &dest)
            .await
            .expect_err("a download with no body bytes must fail");
        server.abort();

        assert!(
            error.to_string().contains("broken-artifact.bin"),
            "error must name the asset: {error:#}"
        );
        assert!(!tokio::fs::try_exists(&dest).await.unwrap());
        assert_eq!(entry_names(dir.path()).await, Vec::<String>::new());
    }

    #[tokio::test]
    async fn matching_digest_publishes_asset() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let server = spawn_full_artifact_server(listener, Arc::clone(&requests));
        let expected = whole_artifact();
        let asset = Asset {
            browser_download_url: format!("{base}/artifact.bin"),
            name: "artifact.bin".to_owned(),
            size: TEST_TOTAL,
            digest: Some(format!("sha256:{}", sha256_hex(&expected))),
        };
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("artifact.bin");

        download_asset(&asset, &dest)
            .await
            .expect("matching digest should publish the asset");
        server.abort();

        assert_eq!(tokio::fs::read(&dest).await.unwrap(), expected);
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(
            entry_names(dir.path()).await,
            vec!["artifact.bin".to_owned()]
        );
    }

    #[tokio::test]
    async fn mismatched_digest_fails_without_redownloading() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let server = spawn_full_artifact_server(listener, Arc::clone(&requests));
        let expected = whole_artifact();
        let actual_digest = sha256_hex(&expected);
        let published_digest = "0".repeat(64);
        let asset = Asset {
            browser_download_url: format!("{base}/artifact.bin"),
            name: "artifact.bin".to_owned(),
            size: TEST_TOTAL,
            digest: Some(format!("sha256:{published_digest}")),
        };
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("artifact.bin");

        let error = download_asset(&asset, &dest)
            .await
            .expect_err("mismatched digest must fail");
        server.abort();

        let message = format!("{error:#}");
        assert!(
            message.contains(&published_digest),
            "error must show the expected digest: {message}"
        );
        assert!(
            message.contains(&actual_digest),
            "error must show the actual digest: {message}"
        );
        assert!(
            message.contains("artifact.bin"),
            "error must name the asset: {message}"
        );
        assert_eq!(
            requests.load(Ordering::SeqCst),
            1,
            "digest mismatch must not request the body again"
        );
        assert!(!tokio::fs::try_exists(&dest).await.unwrap());
        assert_eq!(entry_names(dir.path()).await, Vec::<String>::new());
    }

    #[tokio::test]
    async fn missing_digest_still_publishes_asset() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let server = spawn_full_artifact_server(listener, Arc::clone(&requests));
        let expected = whole_artifact();
        let asset = Asset {
            browser_download_url: format!("{base}/artifact.bin"),
            name: "artifact.bin".to_owned(),
            size: TEST_TOTAL,
            digest: None,
        };
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("artifact.bin");

        download_asset(&asset, &dest)
            .await
            .expect("a missing digest should warn and publish the asset");
        server.abort();

        assert_eq!(tokio::fs::read(&dest).await.unwrap(), expected);
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(
            entry_names(dir.path()).await,
            vec!["artifact.bin".to_owned()]
        );
    }

    #[tokio::test]
    async fn download_removes_only_temporary_files_of_dead_processes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = spawn_full_artifact_server(listener, Arc::new(AtomicUsize::new(0)));
        let asset = Asset {
            browser_download_url: format!("{base}/artifact.bin"),
            name: "artifact.bin".to_owned(),
            size: TEST_TOTAL,
            digest: None,
        };
        let dir = tempfile::tempdir().unwrap();
        let dead = i32::MAX;
        let live = format!("artifact.bin.{}.part", std::os::unix::process::parent_id());
        let mut kept = vec![
            live,
            format!("artifact.bin.{dead}.sig"),
            format!("other.bin.{dead}.part"),
        ];
        let removed = [
            format!("artifact.bin.{dead}.part"),
            format!("artifact.bin.{dead}.part.0190.partial"),
        ];
        for name in kept.iter().chain(&removed) {
            tokio::fs::write(dir.path().join(name), b"partial")
                .await
                .unwrap();
        }

        download_asset(&asset, &dir.path().join("artifact.bin"))
            .await
            .unwrap();
        server.abort();

        kept.push("artifact.bin".to_owned());
        kept.sort();
        assert_eq!(entry_names(dir.path()).await, kept);
    }
}
