//! Loopback HTTP helpers for source tests.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// One loopback response.
#[derive(Debug)]
pub(crate) struct Reply {
    pub(crate) status: &'static str,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

impl Reply {
    pub(crate) fn ok(body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            headers: Vec::new(),
            body,
        }
    }
}

async fn serve<F>(handler: F, delay: Duration) -> String
where
    F: Fn(&str, &str) -> Reply + Send + Sync + 'static,
{
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback server");
    let addr = listener.local_addr().expect("loopback address");
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                    let Ok(count) = stream.read(&mut chunk).await else {
                        return;
                    };
                    if count == 0 {
                        return;
                    }
                    request.extend_from_slice(&chunk[..count]);
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                let text = String::from_utf8_lossy(&request).into_owned();
                let method = text
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().next())
                    .unwrap_or("")
                    .to_owned();
                let reply = handler(&method, &text);
                let mut head = format!(
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    reply.status,
                    reply.body.len()
                );
                for (name, value) in reply.headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");
                if stream.write_all(head.as_bytes()).await.is_err() {
                    return;
                }
                let _ = stream.write_all(&reply.body).await;
            });
        }
    });

    format!("http://{addr}")
}

/// Runs a loopback server and returns its base URL.
///
/// The handler receives the request method and the raw request headers, so a
/// test can count GETs or inspect conditional headers.
pub(crate) async fn spawn_server<F>(handler: F) -> String
where
    F: Fn(&str, &str) -> Reply + Send + Sync + 'static,
{
    serve(handler, Duration::ZERO).await
}

/// Runs a loopback server that waits before answering every request.
pub(crate) async fn spawn_delayed_server<F>(handler: F, delay: Duration) -> String
where
    F: Fn(&str, &str) -> Reply + Send + Sync + 'static,
{
    serve(handler, delay).await
}

/// Answers a HEAD range probe or a GET range request with part of `body`.
pub(crate) fn ranged_reply(body: Vec<u8>, method: &str, request: &str) -> Reply {
    let total = body.len() as u64;
    if method == "HEAD" {
        return Reply {
            status: "206 Partial Content",
            headers: vec![("Content-Range".to_owned(), format!("bytes 0-0/{total}"))],
            body: Vec::new(),
        };
    }
    let range = request
        .lines()
        .find(|line| line.to_ascii_lowercase().starts_with("range:"))
        .and_then(|line| line.split_once('='))
        .and_then(|(_, value)| value.trim().split_once('-'))
        .and_then(|(start, end)| start.parse::<u64>().ok().zip(end.parse::<u64>().ok()));
    let (start, end) = range.unwrap_or((0, total.saturating_sub(1)));
    let last = total.saturating_sub(1);
    let start = start.min(last);
    let end = end.min(last).max(start);
    let body = if body.is_empty() {
        Vec::new()
    } else {
        body[start as usize..=end as usize].to_vec()
    };
    Reply {
        status: "206 Partial Content",
        headers: vec![(
            "Content-Range".to_owned(),
            format!("bytes {start}-{end}/{total}"),
        )],
        body,
    }
}

/// Encodes bytes as gzip for catalogue-response tests.
pub(crate) fn gzip(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write as _;

    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).expect("gzip test body");
    encoder.finish().expect("finish gzip test body")
}
