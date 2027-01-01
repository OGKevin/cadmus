use super::{PurchasesSession, ReaderDictRpc};
use crate::db::Database;
use crate::device::inhibitor::Inhibitor;
use crate::dictionary::source::reader_dict::license::ReaderDictLicense;
use crate::dictionary::test_support::{Reply, spawn_server};
use crate::dictionary::{CatalogueEntry, DictionaryService, SourceId};
use crate::encryption::{Encryption, Purpose};
use crate::runtime::Job;
use cadmus_api_proto::cadmus::api::public::v1::{
    DictionaryKind as ProtoKind, ReaderDictExt, ReaderDictPurchaseStatus,
};
use cadmus_api_proto::cadmus::api::shared::v1::Locale;
use connectrpc::ErrorCode;
use secrecy::SecretString;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use tempfile::TempDir;

const TOKEN: &str = "rd_secret_token";
const PIN: &str = "123456";

struct Harness {
    rpc: Arc<ReaderDictRpc>,
    _session: PurchasesSession,
    addr: SocketAddr,
    _listener: Job<()>,
    requests: Arc<AtomicUsize>,
    paid: Arc<AtomicBool>,
    _database_dir: TempDir,
    _dict_dir: TempDir,
}

fn paid_entry(key: &str, from: &str, to: &str) -> CatalogueEntry {
    CatalogueEntry {
        source: SourceId::ReaderDictPaid,
        key: key.to_owned(),
        from_lang: from.to_owned(),
        to_lang: to.to_owned(),
        name: Some("Dictionary".to_owned()),
        native_name: None,
        words: 100,
        version: "2026-04-01".to_owned(),
        released: None,
    }
}

fn json_reply(body: &str) -> Reply {
    Reply {
        status: "200 OK",
        headers: vec![
            ("Content-Type".to_owned(), "application/json".to_owned()),
            (
                "Date".to_owned(),
                "Fri, 01 Jan 2027 00:00:00 GMT".to_owned(),
            ),
        ],
        body: body.as_bytes().to_vec(),
    }
}

/// Answers like reader.dict. The purchase stays pending until `paid` is set,
/// because the background check runs as soon as a purchase exists.
fn reader_dict_server(
    requests: Arc<AtomicUsize>,
    paid: Arc<AtomicBool>,
) -> impl Fn(&str, &str) -> Reply + Send + Sync {
    move |method, request| {
        requests.fetch_add(1, Ordering::SeqCst);
        let first_line = request.lines().next().unwrap_or("");
        let authorized = request
            .to_ascii_lowercase()
            .contains(&format!("authorization: bearer {TOKEN}"));
        if method == "POST" && first_line.starts_with("POST /api/v1/license/purchases ") {
            return json_reply(&format!(
                r#"{{"purchase":"01KDCX0001","token":"{TOKEN}","code":"WDJB-MJHT","url":"https://www.reader-dict.com/device/WDJB-MJHT","ignored":true}}"#
            ));
        }
        if method == "POST" && first_line.starts_with("POST /api/v1/license/restores ") {
            if !authorized {
                return json_reply(r#"{"error":"unauthorized"}"#);
            }
            return json_reply(r#"{"code":"REST-CODE","ignored":true}"#);
        }
        if method == "GET" && first_line.starts_with("GET /api/v1/license ") {
            if !authorized {
                return json_reply(r#"{"error":"unauthorized"}"#);
            }
            let status = if paid.load(Ordering::SeqCst) {
                "active"
            } else {
                "pending"
            };
            return json_reply(&format!(
                r#"{{"dictionaries":[{{"id":"es-fr","status":"{status}","purchase":"01KDCX0001","ignored":true}}]}}"#
            ));
        }
        Reply {
            status: "404 Not Found",
            headers: Vec::new(),
            body: b"{}".to_vec(),
        }
    }
}

async fn database() -> (Database, TempDir) {
    crate::crypto::init_crypto_provider();
    let dir = TempDir::new().expect("database dir");
    let mut database = Database::new(dir.path().join("cadmus.sqlite"))
        .await
        .expect("database");
    database.init_for_test(0).await.expect("migrations");
    (database, dir)
}

async fn seed_license(database: &Database, origin: &str, items: &[(&str, &str, i64)]) {
    let token = Encryption::development()
        .encrypt(
            Purpose::ReaderDictLicense,
            &SecretString::from(TOKEN.to_owned()),
        )
        .expect("encrypt the token");
    sqlx::query!(
        "INSERT INTO reader_dict_license (origin, token, rejected) VALUES (?, ?, 0)",
        origin,
        token.as_slice(),
    )
    .execute(database.pool())
    .await
    .expect("license row");
    for (dictionary, status, needs_restore) in items {
        sqlx::query!(
            "INSERT INTO reader_dict_license_item (origin, dictionary, status, purchase, needs_restore) VALUES (?, ?, ?, ?, ?)",
            origin,
            *dictionary,
            *status,
            "01KDCX",
            *needs_restore,
        )
        .execute(database.pool())
        .await
        .expect("license item");
    }
}

async fn build_rpc(
    database: &Database,
    dict_dir: &TempDir,
    encryption: &Encryption,
    url: &str,
) -> Result<(Arc<ReaderDictRpc>, PurchasesSession), crate::dictionary::DictionaryError> {
    let service =
        DictionaryService::with_base_urls(database, dict_dir.path(), Some(url.to_owned()))?;
    service
        .seed_catalogue_for_test(&[paid_entry("es-fr", "es", "fr")])
        .await?;
    let license = ReaderDictLicense::at(database, encryption, url)?;
    let (rpc, session) = ReaderDictRpc::new(license);
    Ok((Arc::new(rpc), session))
}

async fn spawn_listener(
    rpc: Arc<ReaderDictRpc>,
    token: Option<&str>,
    internal: bool,
) -> (SocketAddr, Job<()>) {
    let accept = crate::api::serve::bind("127.0.0.1:0".parse().expect("address"))
        .await
        .expect("bind");
    let addr = accept.local_addr().expect("listener address");
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let (hub, _events) = crate::view::hub_channel();
    let inhibitor = Inhibitor::noop();
    let auth_failures = Arc::new(AtomicU32::new(0));
    let token = token.map(|token| SecretString::from(token.to_owned()));
    let job = Job::spawn(move |cancel| async move {
        crate::api::serve::listen(
            cancel,
            accept,
            crate::api::serve::ListenConfig {
                token,
                locale: Locale::LOCALE_EN,
                site_root: None,
                scope: if internal {
                    crate::api::serve::Scope::Internal
                } else {
                    crate::api::serve::Scope::Public
                },
                file_root: None,
                auth_failures,
                register: Box::new(move |_shared, router| {
                    if internal {
                        crate::api::internal_rpc::register(router)
                    } else {
                        ReaderDictExt::register(Arc::clone(&rpc), router)
                    }
                }),
            },
            tx,
            hub,
            inhibitor,
        )
        .await;
    });
    (addr, job)
}

async fn harness() -> Harness {
    let (database, database_dir) = database().await;
    let dict_dir = TempDir::new().expect("dict dir");
    let requests = Arc::new(AtomicUsize::new(0));
    let handler_requests = Arc::clone(&requests);
    let paid = Arc::new(AtomicBool::new(false));
    let url = spawn_server(reader_dict_server(handler_requests, Arc::clone(&paid))).await;
    let encryption = Encryption::development();
    let (rpc, session) = build_rpc(&database, &dict_dir, &encryption, &url)
        .await
        .expect("purchases rpc");
    let (addr, listener) = spawn_listener(Arc::clone(&rpc), Some(PIN), false).await;
    Harness {
        rpc,
        _session: session,
        addr,
        _listener: listener,
        requests,
        paid,
        _database_dir: database_dir,
        _dict_dir: dict_dir,
    }
}

async fn http_post(addr: SocketAddr, path: &str, auth: Option<&str>, body: &str) -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    let auth_header = auth
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost:{}\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\n{auth_header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        addr.port(),
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write request");
    let mut response = Vec::new();
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        stream.read_to_end(&mut response),
    )
    .await
    .expect("response timeout")
    .expect("read response");
    String::from_utf8_lossy(&response).into_owned()
}

fn dechunk(mut body: &str) -> String {
    let mut out = String::new();
    while let Some((line, rest)) = body.split_once("\r\n") {
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
            .expect("chunk size");
        if size == 0 {
            break;
        }
        out.push_str(&rest[..size]);
        body = &rest[size + 2..];
    }
    out
}

fn response_body(response: &str) -> String {
    let (head, body) = response.split_once("\r\n\r\n").expect("response headers");
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        dechunk(body)
    } else {
        body.to_owned()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn start_purchase_without_pin_is_refused_and_contacts_nothing() {
    let harness = harness().await;
    let response = http_post(
        harness.addr,
        "/cadmus.api.public.v1.ReaderDict/StartPurchase",
        None,
        r#"{"id":"reader-dict-paid:es-fr"}"#,
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 401"), "{response}");
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(harness.requests.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_listener_does_not_serve_purchases() {
    let (database, _database_dir) = database().await;
    let dict_dir = TempDir::new().expect("dict dir");
    let requests = Arc::new(AtomicUsize::new(0));
    let url = spawn_server(reader_dict_server(Arc::clone(&requests), Arc::default())).await;
    let (rpc, session) = build_rpc(&database, &dict_dir, &Encryption::development(), &url)
        .await
        .expect("purchases rpc");
    let (addr, _listener) = spawn_listener(rpc, None, true).await;
    let response = http_post(
        addr,
        "/cadmus.api.public.v1.ReaderDict/GetPurchases",
        None,
        "{}",
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 404"), "{response}");
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    drop(session);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn purchase_and_restore_answer_with_details_and_never_expose_the_token() {
    let harness = harness().await;
    let authorization = format!("Bearer {PIN}");

    let purchase_response = http_post(
        harness.addr,
        "/cadmus.api.public.v1.ReaderDict/StartPurchase",
        Some(&authorization),
        r#"{"id":"reader-dict-paid:es-fr","locale":"en"}"#,
    )
    .await;
    assert!(
        purchase_response.starts_with("HTTP/1.1 200"),
        "{purchase_response}"
    );
    assert!(!purchase_response.contains(TOKEN), "{purchase_response}");
    let json: serde_json::Value =
        serde_json::from_str(&response_body(&purchase_response)).expect("purchase json");
    let pending = &json["pending"][0];
    assert_eq!(pending["id"], "reader-dict-paid:es-fr");
    assert_eq!(pending["code"], "WDJB-MJHT");
    assert_eq!(
        pending["url"],
        "https://www.reader-dict.com/device/WDJB-MJHT"
    );
    assert_eq!(pending["fromLanguage"], "es");
    assert_eq!(pending["toLanguage"], "fr");
    assert_eq!(pending["kind"], "DICTIONARY_KIND_BILINGUAL");
    assert!(pending["expires"].is_string(), "{pending}");

    let get_response = http_post(
        harness.addr,
        "/cadmus.api.public.v1.ReaderDict/GetPurchases",
        Some(&authorization),
        "{}",
    )
    .await;
    assert!(get_response.starts_with("HTTP/1.1 200"), "{get_response}");
    assert!(!get_response.contains(TOKEN), "{get_response}");

    harness.paid.store(true, Ordering::SeqCst);
    harness.rpc.license.check().await.expect("check license");
    let snapshot = harness.rpc.purchases().await.expect("snapshot");
    assert_eq!(snapshot.dictionaries.len(), 1);
    let dictionary = &snapshot.dictionaries[0];
    assert_eq!(dictionary.id, "reader-dict-paid:es-fr");
    assert_eq!(dictionary.status, ReaderDictPurchaseStatus::Active);
    assert_eq!(dictionary.order, "01KDCX0001");
    assert_eq!(dictionary.from_language, "es");
    assert_eq!(dictionary.to_language, "fr");
    assert_eq!(dictionary.kind, ProtoKind::Bilingual);

    let restore_response = http_post(
        harness.addr,
        "/cadmus.api.public.v1.ReaderDict/StartRestore",
        Some(&authorization),
        "{}",
    )
    .await;
    assert!(
        restore_response.starts_with("HTTP/1.1 200"),
        "{restore_response}"
    );
    assert!(!restore_response.contains(TOKEN), "{restore_response}");
    let snapshot = harness.rpc.purchases().await.expect("snapshot");
    let restore = snapshot.restore.as_option().expect("pending restore");
    assert_eq!(restore.code, "REST-CODE");
    assert!(restore.expires.as_option().is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn free_dictionary_is_invalid_argument() {
    let harness = harness().await;
    let error = harness
        .rpc
        .start_purchase("reader-dict-monolingual:fr", "")
        .await
        .expect_err("free dictionary");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_dictionary_is_not_found() {
    let harness = harness().await;
    let error = harness
        .rpc
        .start_purchase("reader-dict-paid:zz-zz", "")
        .await
        .expect_err("unknown dictionary");
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(harness.requests.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_error_is_internal() {
    let (database, _database_dir) = database().await;
    let dict_dir = TempDir::new().expect("dict dir");
    let url = spawn_server(|_, _| Reply {
        status: "500 Internal Server Error",
        headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
        body: br#"{"error":"server_error"}"#.to_vec(),
    })
    .await;
    let (rpc, session) = build_rpc(&database, &dict_dir, &Encryption::development(), &url)
        .await
        .expect("purchases rpc");
    let error = rpc
        .start_purchase("reader-dict-paid:es-fr", "en")
        .await
        .expect_err("server error");
    assert_eq!(error.code, ErrorCode::Internal);
    drop(session);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_device_key_is_failed_precondition() {
    let (database, _database_dir) = database().await;
    let dict_dir = TempDir::new().expect("dict dir");
    let requests = Arc::new(AtomicUsize::new(0));
    let url = spawn_server(reader_dict_server(Arc::clone(&requests), Arc::default())).await;
    let (rpc, session) = build_rpc(&database, &dict_dir, &Encryption::unavailable(), &url)
        .await
        .expect("purchases rpc");
    let error = rpc
        .start_purchase("reader-dict-paid:es-fr", "en")
        .await
        .expect_err("no device key");
    assert_eq!(error.code, ErrorCode::FailedPrecondition);
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    drop(session);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remove_purchase_reports_needs_restore_and_works_for_paid_and_bundle_ids() {
    let (database, _database_dir) = database().await;
    let dict_dir = TempDir::new().expect("dict dir");
    let requests = Arc::new(AtomicUsize::new(0));
    let url = spawn_server(reader_dict_server(Arc::clone(&requests), Arc::default())).await;
    let (rpc, session) = build_rpc(&database, &dict_dir, &Encryption::development(), &url)
        .await
        .expect("purchases rpc");
    seed_license(
        &database,
        &url,
        &[
            ("de-fr", "active", 0),
            ("es-fr", "active", 1),
            ("fr-fr", "active", 1),
        ],
    )
    .await;

    let snapshot = rpc.purchases().await.expect("purchases");
    let es_fr = snapshot
        .dictionaries
        .iter()
        .find(|dictionary| dictionary.id == "reader-dict-paid:es-fr")
        .expect("es-fr");
    assert_eq!(es_fr.status, ReaderDictPurchaseStatus::NeedsRestore);
    let fr_fr = snapshot
        .dictionaries
        .iter()
        .find(|dictionary| dictionary.id == "reader-dict-monolingual:fr")
        .expect("fr-fr");
    assert_eq!(fr_fr.status, ReaderDictPurchaseStatus::NeedsRestore);
    let de_fr = snapshot
        .dictionaries
        .iter()
        .find(|dictionary| dictionary.id == "reader-dict-paid:de-fr")
        .expect("de-fr");
    assert_eq!(de_fr.status, ReaderDictPurchaseStatus::Active);

    let removed = rpc
        .remove_purchase("reader-dict-paid:es-fr")
        .await
        .expect("remove paid");
    assert!(
        !removed
            .dictionaries
            .iter()
            .any(|dictionary| dictionary.id == "reader-dict-paid:es-fr")
    );
    assert!(
        removed
            .dictionaries
            .iter()
            .any(|dictionary| dictionary.id == "reader-dict-monolingual:fr")
    );

    let removed = rpc
        .remove_purchase("reader-dict-monolingual:fr")
        .await
        .expect("remove bundle");
    assert!(
        !removed
            .dictionaries
            .iter()
            .any(|dictionary| dictionary.id == "reader-dict-monolingual:fr")
    );
    assert!(
        removed
            .dictionaries
            .iter()
            .any(|dictionary| dictionary.id == "reader-dict-paid:de-fr")
    );

    let error = rpc
        .remove_purchase("reader-dict-paid:de-fr")
        .await
        .expect_err("active item");
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = rpc
        .remove_purchase("reader-dict-paid:zz-zz")
        .await
        .expect_err("unknown item");
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    drop(session);
}
