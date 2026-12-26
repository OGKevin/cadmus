//! Loopback HTTP servers and dictionary files for tests.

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
                let header_end = loop {
                    if let Some(position) =
                        request.windows(4).position(|window| window == b"\r\n\r\n")
                    {
                        break position + 4;
                    }
                    let Ok(count) = stream.read(&mut chunk).await else {
                        return;
                    };
                    if count == 0 {
                        return;
                    }
                    request.extend_from_slice(&chunk[..count]);
                };
                let length = content_length(&request[..header_end]);
                while request.len() < header_end + length {
                    let Ok(count) = stream.read(&mut chunk).await else {
                        break;
                    };
                    if count == 0 {
                        break;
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

fn content_length(headers: &[u8]) -> usize {
    String::from_utf8_lossy(headers)
        .lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse().ok())
        .unwrap_or(0)
}

/// Runs a loopback server and returns its base URL.
///
/// The handler receives the request method and the raw request, headers and
/// body, so a test can count GETs or inspect conditional headers.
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

/// Compresses `content` like `dictzip` does: separately readable chunks of
/// `chunk_length` bytes, an empty final block, a checksum and the size.
pub(crate) fn dictzip(content: &[u8], chunk_length: u16) -> Vec<u8> {
    use flate2::{Compress, Compression, Crc, FlushCompress};

    let mut compressor = Compress::new(Compression::default(), false);
    let mut chunks = Vec::new();
    for chunk in content.chunks(usize::from(chunk_length)) {
        let mut compressed = Vec::with_capacity(chunk.len() * 2 + 64);
        compressor
            .compress_vec(chunk, &mut compressed, FlushCompress::Full)
            .expect("compress chunk");
        chunks.push(compressed);
    }
    let mut final_block = Vec::with_capacity(64);
    compressor
        .compress_vec(&[], &mut final_block, FlushCompress::Finish)
        .expect("finish stream");
    let mut checksum = Crc::new();
    checksum.update(content);

    let table_length = 2 * chunks.len() as u16;
    let mut file = vec![0x1f, 0x8b, 8, 0b0000_1100, 0, 0, 0, 0, 2, 3];
    file.extend_from_slice(&(10 + table_length).to_le_bytes());
    file.extend_from_slice(b"RA");
    file.extend_from_slice(&(6 + table_length).to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&chunk_length.to_le_bytes());
    file.extend_from_slice(&(chunks.len() as u16).to_le_bytes());
    for chunk in &chunks {
        file.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
    }
    file.extend_from_slice(b"words.dict\0");
    for chunk in &chunks {
        file.extend_from_slice(chunk);
    }
    file.extend_from_slice(&final_block);
    file.extend_from_slice(&checksum.sum().to_le_bytes());
    file.extend_from_slice(&(content.len() as u32).to_le_bytes());
    file
}

/// Records an index file as the indexing task does. Without `dict_id`, the file
/// waits for indexing.
pub(crate) async fn record_index_file(
    pool: &sqlx::SqlitePool,
    index_path: &std::path::Path,
    dict_id: Option<i64>,
) {
    use crate::helpers::Fingerprint as _;

    let stamp = index_path.stamp().expect("index file stamp");
    sqlx::query!(
        "INSERT OR REPLACE INTO dictionary_index_file (index_path, dict_id, mtime, size) VALUES (?, ?, ?, ?)",
        index_path.display().to_string(),
        dict_id,
        stamp.mtime.map(i64::from),
        i64::from(stamp.size),
    )
    .execute(pool)
    .await
    .expect("record index file");
}
