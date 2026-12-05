//! Loopback HTTP server standing in for the GitHub API in tests.
//!
//! The client builds its REST URLs on this server's address, so tests exercise
//! the real request building, headers, status handling and JSON parsing
//! without touching the network.

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// One canned answer from [`MockGithub`].
pub(crate) struct MockResponse {
    pub(crate) status: u16,
    pub(crate) body: String,
    pub(crate) headers: Vec<(String, String)>,
}

impl MockResponse {
    pub(crate) fn json(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            body: body.into(),
            headers: Vec::new(),
        }
    }

    pub(crate) fn with_header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    pub(crate) fn not_found() -> Self {
        Self {
            status: 404,
            body: r#"{"message":"Not Found"}"#.to_owned(),
            headers: Vec::new(),
        }
    }
}

/// A loopback server that records request paths and answers with canned bodies.
pub(crate) struct MockGithub {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
}

impl MockGithub {
    /// Starts serving until the test runtime shuts down.
    pub(crate) async fn start<F>(handler: F) -> Self
    where
        F: Fn(&str) -> MockResponse + Send + Sync + 'static,
    {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock GitHub");
        let port = listener.local_addr().expect("mock address").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let recorded = Arc::clone(&recorded);
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buffer = Vec::new();
                    let mut chunk = [0u8; 4096];
                    while !buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                        match stream.read(&mut chunk).await {
                            Ok(0) | Err(_) => break,
                            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                        }
                    }
                    let request = String::from_utf8_lossy(&buffer);
                    let target = request
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("")
                        .to_owned();
                    recorded
                        .lock()
                        .expect("record request")
                        .push(target.clone());

                    let response = handler(&target);
                    let reason = match response.status {
                        200 => "OK",
                        404 => "Not Found",
                        401 => "Unauthorized",
                        500 => "Internal Server Error",
                        _ => "Status",
                    };
                    let mut head = format!(
                        "HTTP/1.1 {} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                        response.status,
                        response.body.len()
                    );
                    for (name, value) in &response.headers {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(response.body.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        Self { port, requests }
    }

    pub(crate) fn base_uri(&self) -> http::Uri {
        format!("http://127.0.0.1:{}", self.port)
            .parse()
            .expect("mock base uri")
    }

    /// Paths and queries served, in arrival order.
    pub(crate) fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("read requests").clone()
    }
}
