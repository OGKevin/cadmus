//! The reader.dict license API, called with the client of the reader.dict source.

use std::collections::HashMap;

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{LicenseError, LicenseItem, LicenseStatus};
use crate::dictionary::DictionaryKind;
use crate::dictionary::source::reader_dict::{ReaderDict, rate_limit_wait};
use crate::dictionary::source::{authenticate, read_body_bounded, response_header};

const APP: &str = "cadmus";
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// A Purchase or Restore created by reader.dict.
#[derive(Debug, Deserialize)]
pub(super) struct Created {
    #[serde(default)]
    pub(super) token: Option<SecretString>,
    pub(super) code: String,
    #[serde(default)]
    pub(super) url: Option<String>,
}

impl ReaderDict {
    /// Sends `POST /api/v1/license/purchases` with the app name, dictionary,
    /// kind (`single` or `universal`), and a valid locale when one was given.
    /// It never sends an amount and never names a payment provider. The stored
    /// token goes as a bearer token when there is one.
    ///
    /// The payment address is accepted only when it is HTTPS, or HTTP when the
    /// configured reader.dict address itself is HTTP.
    pub(super) async fn create_purchase(
        &self,
        token: Option<&SecretString>,
        dictionary: &str,
        kind: DictionaryKind,
        locale: Option<&str>,
    ) -> Result<Created, LicenseError> {
        let body = PurchaseRequest {
            app: APP,
            dictionary,
            kind: kind_parameter(kind)?,
            locale,
        };
        let url = format!("{}/api/v1/license/purchases", self.base_url);
        let response = self.post(&url, token, &body).await?;
        let mut created = parse_created(checked_body(response).await?)?;
        let payment_url = created.url.as_deref().ok_or_else(|| {
            LicenseError::Service("reader.dict returned no payment address".to_owned())
        })?;
        created.url = Some(payment_address(
            payment_url,
            self.base_url.starts_with("http://"),
        )?);
        Ok(created)
    }

    /// Sends `POST /api/v1/license/restores` with the app name, and the stored
    /// token as a bearer token when there is one.
    pub(super) async fn create_restore(
        &self,
        token: Option<&SecretString>,
    ) -> Result<Created, LicenseError> {
        let body = RestoreRequest { app: APP };
        let url = format!("{}/api/v1/license/restores", self.base_url);
        let response = self.post(&url, token, &body).await?;
        let created = parse_created(checked_body(response).await?)?;
        Ok(Created {
            url: None,
            ..created
        })
    }

    /// Sends `GET /api/v1/license` with the token as a bearer token and
    /// `Accept: application/json`, merging repeated dictionary entries.
    pub(super) async fn license(
        &self,
        token: &SecretString,
    ) -> Result<Vec<LicenseItem>, LicenseError> {
        let url = format!("{}/api/v1/license", self.base_url);
        let request = self.http.get(&url).header(ACCEPT, "application/json");
        let response = authenticate(request, Some(token))
            .send()
            .await
            .map_err(request_error)?;
        let body = checked_body(response).await?;
        let parsed: LicenseBody = parse_json(&body)?;
        Ok(merge_license_items(
            parsed.dictionaries.into_iter().filter_map(license_item),
        ))
    }

    /// Sends one JSON `POST`; the HTTP client never repeats a `POST`.
    async fn post<T: Serialize + ?Sized>(
        &self,
        url: &str,
        token: Option<&SecretString>,
        body: &T,
    ) -> Result<reqwest::Response, LicenseError> {
        let body = serde_json::to_vec(body).map_err(request_error)?;
        let builder = self
            .http
            .post(url)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .body(body);
        let builder = match token {
            Some(token) => builder.bearer_auth(token.expose_secret()),
            None => builder,
        };
        builder.send().await.map_err(request_error)
    }
}

#[derive(Serialize)]
struct PurchaseRequest<'a> {
    app: &'static str,
    dictionary: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    locale: Option<&'a str>,
}

#[derive(Serialize)]
struct RestoreRequest {
    app: &'static str,
}

#[derive(Deserialize)]
struct LicenseBody {
    dictionaries: Vec<Value>,
}

fn request_error(error: impl std::fmt::Display) -> LicenseError {
    LicenseError::Network(format!("reader.dict request failed: {error}"))
}

fn kind_parameter(kind: DictionaryKind) -> Result<&'static str, LicenseError> {
    match kind {
        DictionaryKind::Bilingual => Ok("single"),
        DictionaryKind::Universal => Ok("universal"),
        DictionaryKind::Monolingual => Err(LicenseError::Network(
            "monolingual dictionaries cannot be purchased".to_owned(),
        )),
    }
}

fn parse_created(body: Vec<u8>) -> Result<Created, LicenseError> {
    let created: Created = parse_json(&body)?;
    if !valid_code(&created.code) {
        return Err(LicenseError::Service(
            "reader.dict returned an invalid code".to_owned(),
        ));
    }
    Ok(created)
}

fn valid_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 32
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn license_item(entry: Value) -> Option<LicenseItem> {
    let object = entry.as_object()?;
    let dictionary = object.get("id")?.as_str()?.to_owned();
    let status = match object.get("status").and_then(Value::as_str) {
        Some("pending") => LicenseStatus::Pending,
        Some("active") => LicenseStatus::Active,
        Some("revoked") => LicenseStatus::Revoked,
        _ => LicenseStatus::Unknown,
    };
    let purchase = object
        .get("purchase")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(LicenseItem {
        dictionary,
        status,
        purchase,
    })
}

/// Merges repeated entries for one dictionary, keeping the best status in the
/// order active, pending, revoked, unknown.
fn merge_license_items(items: impl Iterator<Item = LicenseItem>) -> Vec<LicenseItem> {
    let mut merged = Vec::new();
    let mut positions = HashMap::new();
    for item in items {
        match positions.get(&item.dictionary).copied() {
            Some(position) => {
                let current: &mut LicenseItem = &mut merged[position];
                if status_rank(item.status) >= status_rank(current.status) {
                    *current = item;
                }
            }
            None => {
                positions.insert(item.dictionary.clone(), merged.len());
                merged.push(item);
            }
        }
    }
    merged
}

fn status_rank(status: LicenseStatus) -> u8 {
    match status {
        LicenseStatus::Active => 3,
        LicenseStatus::Pending => 2,
        LicenseStatus::Revoked => 1,
        LicenseStatus::NeedsRestore | LicenseStatus::Unknown => 0,
    }
}

async fn checked_body(response: reqwest::Response) -> Result<Vec<u8>, LicenseError> {
    let status = response.status();
    if status.is_success() {
        return read_response_body(response).await;
    }
    let retry_after = response_header(&response, "retry-after");
    let body = read_response_body(response).await.unwrap_or_default();
    Err(map_failure(status, retry_after.as_deref(), &body))
}

async fn read_response_body(response: reqwest::Response) -> Result<Vec<u8>, LicenseError> {
    read_body_bounded(response, MAX_BODY_BYTES)
        .await
        .map_err(|_| LicenseError::Network("reader.dict response could not be read".to_owned()))
}

/// Only a `401` whose JSON body has an `error` string rejects the license; a
/// web page, also with status `401`, maps to a service error and never rejects
/// it. A `409` with a JSON `error` means the dictionary is already active.
fn map_failure(status: StatusCode, retry_after: Option<&str>, body: &[u8]) -> LicenseError {
    let json_error = has_error_field(body);
    match status {
        StatusCode::UNAUTHORIZED if json_error => LicenseError::Rejected,
        StatusCode::CONFLICT if json_error => LicenseError::AlreadyActive,
        StatusCode::TOO_MANY_REQUESTS => LicenseError::RateLimited(rate_limit_wait(retry_after)),
        _ => service_failure(status, body),
    }
}

fn service_failure(status: StatusCode, body: &[u8]) -> LicenseError {
    match error_field(body).filter(|value| valid_error_value(value)) {
        Some(error) => LicenseError::Service(format!(
            "reader.dict returned {} ({error})",
            status.as_u16()
        )),
        None => LicenseError::Service(format!("reader.dict returned {}", status.as_u16())),
    }
}

fn error_field(body: &[u8]) -> Option<String> {
    let object = serde_json::from_slice::<serde_json::Map<String, Value>>(body).ok()?;
    let value = object.get("error")?.as_str()?;
    Some(value.to_owned())
}

fn valid_error_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn has_error_field(body: &[u8]) -> bool {
    error_field(body).is_some()
}

fn parse_json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, LicenseError> {
    serde_json::from_slice(body).map_err(|_| {
        LicenseError::Service("reader.dict returned an unexpected response".to_owned())
    })
}

/// Accepts an HTTPS address, or HTTP only when `allow_http` is set because the
/// configured reader.dict address itself is HTTP. A host is required.
fn payment_address(raw: &str, allow_http: bool) -> Result<String, LicenseError> {
    let parsed = reqwest::Url::parse(raw).map_err(|_| LicenseError::UnsafeAddress)?;
    let accepted = match parsed.scheme() {
        "https" => true,
        "http" => allow_http,
        _ => false,
    };
    if !accepted || parsed.host_str().is_none() {
        return Err(LicenseError::UnsafeAddress);
    }
    Ok(raw.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::SourceId;
    use crate::dictionary::test_support::{Reply, spawn_server};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn backends() {
        crate::crypto::init_crypto_provider();
    }

    fn open(base_url: &str) -> ReaderDict {
        ReaderDict::new(base_url, SourceId::ReaderDictPaid).unwrap()
    }

    fn header(request: &str, name: &str) -> Option<String> {
        request
            .lines()
            .skip(1)
            .take_while(|line| !line.is_empty())
            .filter_map(|line| line.split_once(':'))
            .find(|(header_name, _)| header_name.trim().eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim().to_owned())
    }

    fn request_body(request: &str) -> &str {
        request
            .split_once("\r\n\r\n")
            .map(|(_, body)| body)
            .unwrap_or("")
    }

    fn created_reply(extra: &str) -> Reply {
        Reply {
            status: "201 Created",
            headers: Vec::new(),
            body: format!(
                r#"{{"purchase":"01KDCX","code":"WDJB-MJHT","url":"https://www.reader-dict.com/device/WDJB-MJHT?lang=auto"{extra}}}"#
            )
            .into_bytes(),
        }
    }

    #[tokio::test]
    async fn purchase_sends_the_documented_request_and_parses_the_answer() {
        backends();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let base = spawn_server(move |_, request| {
            recorded.lock().unwrap().push(request.to_owned());
            created_reply(r#","token":"rd_new_secret""#)
        })
        .await;
        let client = open(&base);
        let token = SecretString::from("rd_existing_secret".to_owned());
        let created = client
            .create_purchase(Some(&token), "es-fr", DictionaryKind::Bilingual, Some("en"))
            .await
            .unwrap();

        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with("POST /api/v1/license/purchases HTTP/1.1"));
        assert_eq!(
            header(&requests[0], "authorization").as_deref(),
            Some("Bearer rd_existing_secret")
        );
        assert_eq!(
            serde_json::from_str::<Value>(request_body(&requests[0])).unwrap(),
            serde_json::json!({
                "app": "cadmus",
                "dictionary": "es-fr",
                "type": "single",
                "locale": "en"
            })
        );
        assert_eq!(created.code, "WDJB-MJHT");
        assert_eq!(
            created.url.as_deref(),
            Some("https://www.reader-dict.com/device/WDJB-MJHT?lang=auto")
        );
        assert_eq!(
            created
                .token
                .as_ref()
                .map(|value| value.expose_secret().to_owned()),
            Some("rd_new_secret".to_owned())
        );
        assert!(!format!("{created:?}").contains("rd_new_secret"));
        assert!(!format!("{created:?}").contains("rd_existing_secret"));
    }

    #[tokio::test]
    async fn restore_sends_the_documented_request_without_a_token() {
        backends();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let base = spawn_server(move |_, request| {
            recorded.lock().unwrap().push(request.to_owned());
            Reply {
                status: "201 Created",
                headers: Vec::new(),
                body: br#"{"token":"rd_restored_secret","code":"WDJB-MJHT"}"#.to_vec(),
            }
        })
        .await;
        let client = open(&base);
        let created = client.create_restore(None).await.unwrap();

        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with("POST /api/v1/license/restores HTTP/1.1"));
        assert_eq!(
            header(&requests[0], "accept").as_deref(),
            Some("application/json")
        );
        assert_eq!(header(&requests[0], "authorization"), None);
        assert_eq!(
            serde_json::from_str::<Value>(request_body(&requests[0])).unwrap(),
            serde_json::json!({ "app": "cadmus" })
        );
        assert_eq!(created.url, None);
        assert_eq!(
            created
                .token
                .as_ref()
                .map(|value| value.expose_secret().to_owned()),
            Some("rd_restored_secret".to_owned())
        );
        assert!(!format!("{created:?}").contains("rd_restored_secret"));
    }

    #[tokio::test]
    async fn license_sends_the_token_and_tolerates_unknown_values() {
        backends();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let base = spawn_server(move |_, request| {
            recorded.lock().unwrap().push(request.to_owned());
            Reply::ok(
                br##"{"dictionaries":[
                    {"id":"es-fr","status":"active","purchase":"01KDCX","unknown":true},
                    {"id":"fr-de","status":"pending","purchase":"01KDCY"},
                    {"id":"it-en","status":"revoked","purchase":"01KDCZ"},
                    {"id":"en-it","status":"coming_soon"},
                    {"status":"active"},
                    {"id":7,"status":"active"}
                ],"extra":"ignored"}"##
                    .to_vec(),
            )
        })
        .await;
        let client = open(&base);
        let token = SecretString::from("rd_license_secret".to_owned());
        let items = client.license(&token).await.unwrap();

        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with("GET /api/v1/license HTTP/1.1"));
        assert_eq!(
            header(&requests[0], "accept").as_deref(),
            Some("application/json")
        );
        assert_eq!(
            header(&requests[0], "authorization").as_deref(),
            Some("Bearer rd_license_secret")
        );
        assert_eq!(
            items,
            vec![
                LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("01KDCX".to_owned()),
                },
                LicenseItem {
                    dictionary: "fr-de".to_owned(),
                    status: LicenseStatus::Pending,
                    purchase: Some("01KDCY".to_owned()),
                },
                LicenseItem {
                    dictionary: "it-en".to_owned(),
                    status: LicenseStatus::Revoked,
                    purchase: Some("01KDCZ".to_owned()),
                },
                LicenseItem {
                    dictionary: "en-it".to_owned(),
                    status: LicenseStatus::Unknown,
                    purchase: None,
                },
            ]
        );
    }

    #[tokio::test]
    async fn refunded_and_rebought_dictionary_keeps_the_best_status() {
        backends();
        let base = spawn_server(|_, _| {
            Reply::ok(
                br#"{"dictionaries":[
                    {"id":"es-fr","status":"revoked","purchase":"OLD"},
                    {"id":"all-fr","status":"active","purchase":"ALL"},
                    {"id":"es-fr","status":"pending","purchase":"NEW"},
                    {"id":"all-fr","status":"active","purchase":"ALL2"}
                ]}"#
                .to_vec(),
            )
        })
        .await;
        let client = open(&base);
        let token = SecretString::from("rd_token".to_owned());
        let items = client.license(&token).await.unwrap();
        assert_eq!(
            items,
            vec![
                LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Pending,
                    purchase: Some("NEW".to_owned()),
                },
                LicenseItem {
                    dictionary: "all-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("ALL2".to_owned()),
                },
            ]
        );
    }

    #[tokio::test]
    async fn unauthorized_with_json_is_rejected() {
        backends();
        let base = spawn_server(|_, _| Reply {
            status: "401 Unauthorized",
            headers: Vec::new(),
            body: br#"{"error":"not_included"}"#.to_vec(),
        })
        .await;
        let client = open(&base);
        let token = SecretString::from("rd_unknown_token".to_owned());
        let error = client.license(&token).await.unwrap_err();
        assert!(matches!(error, LicenseError::Rejected));
        assert!(!format!("{error:?} {error}").contains("not_included"));
    }

    #[tokio::test]
    async fn unauthorized_with_html_is_a_service_failure() {
        backends();
        let base = spawn_server(|_, _| Reply {
            status: "401 Unauthorized",
            headers: Vec::new(),
            body: b"<html><body>Sign in to Wi-Fi</body></html>".to_vec(),
        })
        .await;
        let client = open(&base);
        let token = SecretString::from("rd_unknown_token".to_owned());
        let error = client.license(&token).await.unwrap_err();
        assert!(matches!(error, LicenseError::Service(_)));
        assert!(!format!("{error:?} {error}").contains("Wi-Fi"));
    }

    #[tokio::test]
    async fn conflict_with_json_is_already_active() {
        backends();
        let base = spawn_server(|_, _| Reply {
            status: "409 Conflict",
            headers: Vec::new(),
            body: br#"{"error":"already_active"}"#.to_vec(),
        })
        .await;
        let client = open(&base);
        let error = client
            .create_purchase(None, "es-fr", DictionaryKind::Bilingual, None)
            .await
            .unwrap_err();
        assert!(matches!(error, LicenseError::AlreadyActive));
    }

    #[tokio::test]
    async fn too_many_requests_reports_the_retry_after() {
        backends();
        let base = spawn_server(|_, _| Reply {
            status: "429 Too Many Requests",
            headers: vec![("Retry-After".to_owned(), "90".to_owned())],
            body: Vec::new(),
        })
        .await;
        let client = open(&base);
        match client
            .create_purchase(None, "es-fr", DictionaryKind::Bilingual, None)
            .await
        {
            Err(LicenseError::RateLimited(wait)) => {
                assert_eq!(wait, Duration::from_secs(90));
            }
            other => panic!("expected a rate limit, got {other:?}"),
        }

        let status = StatusCode::TOO_MANY_REQUESTS;
        assert!(matches!(
            map_failure(status, None, b""),
            LicenseError::RateLimited(wait) if wait == Duration::from_secs(60)
        ));
        assert!(matches!(
            map_failure(status, Some("soon"), b""),
            LicenseError::RateLimited(wait) if wait == Duration::from_secs(60)
        ));
        assert!(matches!(
            map_failure(status, Some("1"), b""),
            LicenseError::RateLimited(wait) if wait == Duration::from_secs(5)
        ));
    }

    #[test]
    fn payment_addresses_accept_https_and_development_http() {
        assert_eq!(
            payment_address("https://www.reader-dict.com/device/WDJB-MJHT", false).unwrap(),
            "https://www.reader-dict.com/device/WDJB-MJHT"
        );
        assert!(matches!(
            payment_address("javascript:alert(1)", false),
            Err(LicenseError::UnsafeAddress)
        ));
        assert!(matches!(
            payment_address("http://example.test/device/WDJB-MJHT", false),
            Err(LicenseError::UnsafeAddress)
        ));
        assert_eq!(
            payment_address("http://example.test/device/WDJB-MJHT", true).unwrap(),
            "http://example.test/device/WDJB-MJHT"
        );
        assert!(matches!(
            payment_address("ftp://example.test/device/WDJB-MJHT", true),
            Err(LicenseError::UnsafeAddress)
        ));
    }

    #[tokio::test]
    async fn purchase_refuses_javascript_and_accepts_development_http() {
        backends();
        let unsafe_base = spawn_server(|_, _| Reply {
            status: "201 Created",
            headers: Vec::new(),
            body: br#"{"code":"WDJB-MJHT","url":"javascript:alert(1)"}"#.to_vec(),
        })
        .await;
        let unsafe_client = open(&unsafe_base);
        let error = unsafe_client
            .create_purchase(None, "es-fr", DictionaryKind::Bilingual, None)
            .await
            .unwrap_err();
        assert!(matches!(error, LicenseError::UnsafeAddress));

        let http_base = spawn_server(|_, _| Reply {
            status: "201 Created",
            headers: Vec::new(),
            body: br#"{"code":"WDJB-MJHT","url":"http://example.test/device/WDJB-MJHT"}"#.to_vec(),
        })
        .await;
        let http_client = open(&http_base);
        let created = http_client
            .create_purchase(None, "es-fr", DictionaryKind::Universal, None)
            .await
            .unwrap();
        assert_eq!(
            created.url.as_deref(),
            Some("http://example.test/device/WDJB-MJHT")
        );
    }

    #[tokio::test]
    async fn redirect_to_another_host_drops_the_token() {
        backends();
        let second_seen = Arc::new(Mutex::new(Vec::new()));
        let second_recorded = Arc::clone(&second_seen);
        let second = spawn_server(move |_, request| {
            second_recorded.lock().unwrap().push(request.to_owned());
            Reply::ok(br#"{"dictionaries":[]}"#.to_vec())
        })
        .await;
        let port = reqwest::Url::parse(&second).unwrap().port().unwrap();
        let target = format!("http://localhost:{port}/api/v1/license");
        let first_seen = Arc::new(Mutex::new(Vec::new()));
        let first_recorded = Arc::clone(&first_seen);
        let first = spawn_server(move |_, request| {
            first_recorded.lock().unwrap().push(request.to_owned());
            Reply {
                status: "302 Found",
                headers: vec![("Location".to_owned(), target.clone())],
                body: Vec::new(),
            }
        })
        .await;
        let client = open(&first);
        let token = SecretString::from("rd_redirect_secret".to_owned());
        let items = client.license(&token).await.unwrap();
        assert!(items.is_empty());

        let first_requests = first_seen.lock().unwrap();
        assert_eq!(first_requests.len(), 1);
        assert_eq!(
            header(&first_requests[0], "authorization").as_deref(),
            Some("Bearer rd_redirect_secret")
        );
        let second_requests = second_seen.lock().unwrap();
        assert_eq!(second_requests.len(), 1);
        assert_eq!(header(&second_requests[0], "authorization"), None);
    }

    #[test]
    fn failed_answers_are_service_errors_without_body_text() {
        let error = map_failure(
            StatusCode::BAD_REQUEST,
            None,
            br#"{"error":"unknown_app","message":"Hidden explanation"}"#,
        );
        assert!(matches!(error, LicenseError::Service(_)));
        let message = error.to_string();
        assert!(
            message.contains("reader.dict returned 400 (unknown_app)"),
            "{message}"
        );
        assert!(!message.contains("Hidden"), "{message}");
        assert!(!message.contains("message"), "{message}");

        let error = map_failure(
            StatusCode::INTERNAL_SERVER_ERROR,
            None,
            b"<html>internal secret</html>",
        );
        assert!(matches!(error, LicenseError::Service(_)));
        let message = error.to_string();
        assert!(message.contains("500"), "{message}");
        assert!(!message.contains("secret"), "{message}");
        assert!(!message.contains("html"), "{message}");

        let error = map_failure(
            StatusCode::BAD_REQUEST,
            None,
            br#"{"error":"Bad Error!","message":"Hidden"}"#,
        );
        assert!(matches!(error, LicenseError::Service(_)));
        let message = error.to_string();
        assert!(message.contains("400"), "{message}");
        assert!(!message.contains("Bad"), "{message}");
        assert!(!message.contains("Hidden"), "{message}");
    }

    #[tokio::test]
    async fn html_with_ok_status_is_a_service_failure() {
        backends();
        let base = spawn_server(|_, _| Reply {
            status: "200 OK",
            headers: vec![("Content-Type".to_owned(), "text/html".to_owned())],
            body: b"<html><body>Sign in to Wi-Fi</body></html>".to_vec(),
        })
        .await;
        let client = open(&base);
        let token = SecretString::from("rd_token".to_owned());
        let error = client.license(&token).await.unwrap_err();
        assert!(matches!(error, LicenseError::Service(_)));
        assert!(!format!("{error:?} {error}").contains("Wi-Fi"));
    }

    #[test]
    fn debug_of_created_never_shows_the_token() {
        let created = Created {
            token: Some(SecretString::from("rd_hidden_secret".to_owned())),
            code: "WDJB-MJHT".to_owned(),
            url: Some("https://www.reader-dict.com/device/WDJB-MJHT".to_owned()),
        };
        let debug = format!("{created:?}");
        assert!(!debug.contains("rd_hidden_secret"));
    }
}
