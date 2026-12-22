use super::super::public::turn_on;
use super::DictionaryLookupRpc;
use crate::db::Database;
use crate::device::test_harness::DeviceRuntimeHarness;
use crate::device::wifi::{Essid, NetworkInfo};
use crate::dictionary::{
    DictionaryDb, DictionaryService, MAX_SUGGESTIONS, MAX_WORD_BYTES, SharedDictionaries, SourceId,
    apply_transform, load_dictionaries,
};
use crate::settings::WifiMode;
use crate::view::Event;
use cadmus_api_proto::cadmus::api::public::v1 as public_proto;
use secrecy::ExposeSecret as _;
use sqlx::SqlitePool;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;
use tempfile::TempDir;

struct Fixture {
    rpc: DictionaryLookupRpc,
    dictionaries: SharedDictionaries,
    service: DictionaryService,
    pool: SqlitePool,
    dir: TempDir,
    _database: Database,
    _dictionary_db: DictionaryDb,
}

async fn fixture() -> Fixture {
    crate::crypto::init_crypto_provider();
    let dir = TempDir::new().expect("temp dir");
    let mut database = Database::new(":memory:").await.expect("database");
    database.init_for_test(0).await.expect("library migrations");
    let dictionary_db = DictionaryDb::open(":memory:")
        .await
        .expect("dictionary database");
    let service = DictionaryService::new(&database, dir.path()).expect("dictionary service");
    let dictionaries = SharedDictionaries::default();
    let rpc = DictionaryLookupRpc::new(dictionaries.clone());
    Fixture {
        rpc,
        dictionaries,
        service,
        pool: dictionary_db.pool().clone(),
        dir,
        _database: database,
        _dictionary_db: dictionary_db,
    }
}

impl Fixture {
    async fn reload(&self) {
        let loaded = load_dictionaries(self.dir.path(), &self.pool).await;
        self.dictionaries.replace(loaded);
    }
}

async fn insert_metadata(fixture: &Fixture, dict_id: i64, word: &str) {
    sqlx::query!(
        "INSERT INTO dictionary_index_entry (dict_id, word, offset, size, original) VALUES (?, ?, 0, 0, NULL)",
        dict_id,
        word,
    )
    .execute(&fixture.pool)
    .await
    .expect("insert dictionary metadata entry");
}

async fn seed_files(
    fixture: &Fixture,
    index_path: &Path,
    content_path: &Path,
    entries: &[(&str, Option<&str>, &str)],
    completed: bool,
    all_chars: bool,
    case_sensitive: bool,
) {
    use crate::helpers::Fingerprint as _;

    let mut content = Vec::new();
    let mut rows = Vec::new();
    for (word, original, body) in entries {
        let offset = content.len() as u64;
        content.extend_from_slice(body.as_bytes());
        rows.push((*word, *original, offset, body.len() as u64));
    }
    std::fs::write(content_path, &content).expect("write dictionary content");
    let mut index_text = format!(
        "{}\n{completed}\n{all_chars}\n{case_sensitive}\n",
        content_path.display()
    );
    for (word, original, body) in entries {
        index_text.push_str(word);
        index_text.push('\t');
        index_text.push_str(original.unwrap_or(""));
        index_text.push('\t');
        index_text.push_str(body);
        index_text.push('\n');
    }
    std::fs::write(index_path, index_text.as_bytes()).expect("write dictionary index");
    let fingerprint = index_path.fingerprint().await.expect("fingerprint index");
    let dict_id = sqlx::query_scalar!(
        r#"INSERT INTO dictionary_index_meta
               (fingerprint, total_lines, indexed_lines, completed)
           VALUES (?, ?, ?, ?)
           RETURNING dict_id"#,
        fingerprint.to_string(),
        1_i64,
        1_i64,
        i64::from(completed),
    )
    .fetch_one(&fixture.pool)
    .await
    .expect("insert dictionary meta");
    for (word, original, offset, size) in rows {
        let normalized = apply_transform(word, !all_chars, !case_sensitive);
        let stored_original = original
            .map(str::to_owned)
            .or_else(|| (normalized != word).then(|| word.to_owned()));
        sqlx::query!(
            "INSERT INTO dictionary_index_entry (dict_id, word, offset, size, original) VALUES (?, ?, ?, ?, ?)",
            dict_id,
            normalized,
            offset as i64,
            size as i64,
            stored_original,
        )
        .execute(&fixture.pool)
        .await
        .expect("insert dictionary entry");
    }
    if all_chars {
        insert_metadata(fixture, dict_id, "00-database-allchars").await;
    }
    if case_sensitive {
        let word = if all_chars {
            "00-database-case-sensitive"
        } else {
            "00databasecasesensitive"
        };
        insert_metadata(fixture, dict_id, word).await;
    }
    crate::dictionary::test_support::record_index_file(&fixture.pool, index_path, Some(dict_id))
        .await;
    fixture.reload().await;
}

async fn seed_source(
    fixture: &Fixture,
    key: &str,
    entries: &[(&str, Option<&str>, &str)],
    completed: bool,
    all_chars: bool,
    case_sensitive: bool,
) -> String {
    let dir = fixture
        .service
        .seed_installed_for_test(SourceId::ReaderDictMonolingual, key, "1", false)
        .await
        .expect("seed installed dictionary");
    seed_files(
        fixture,
        &dir.join("seed.index"),
        &dir.join("seed.dict"),
        entries,
        completed,
        all_chars,
        case_sensitive,
    )
    .await;
    format!("reader-dict-monolingual:{key}")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lookup_answers_capital_letter_and_similar_spellings() {
    let fixture = fixture().await;
    let id = seed_source(
        &fixture,
        "one",
        &[
            ("flowing", None, "to move like water"),
            ("run", None, "move fast"),
            ("running", None, "moving"),
        ],
        true,
        false,
        false,
    )
    .await;

    let flowing = fixture.rpc.lookup("Flowing", "").await.expect("flowing");
    assert_eq!(flowing.dictionaries.len(), 1);
    assert_eq!(flowing.dictionaries[0].dictionary, id);
    assert_eq!(flowing.dictionaries[0].entries.len(), 1);
    assert_eq!(flowing.dictionaries[0].entries[0].headword, "flowing");
    assert_eq!(
        flowing.dictionaries[0].entries[0].body,
        "to move like water"
    );
    assert_eq!(
        flowing.dictionaries[0].problem.as_known(),
        Some(public_proto::LookupProblem::Unspecified)
    );
    assert!(flowing.similar.is_empty());

    let runs = fixture.rpc.lookup("runs", "").await.expect("runs");
    assert!(runs.dictionaries[0].entries.is_empty());
    assert_eq!(runs.similar, vec!["run".to_owned()]);
    let runing = fixture.rpc.lookup("runing", "").await.expect("runing");
    assert!(runing.dictionaries[0].entries.is_empty());
    assert_eq!(runing.similar, vec!["running".to_owned()]);
    let nothing = fixture.rpc.lookup("zzzz", "").await.expect("nothing");
    assert!(nothing.similar.is_empty());
    let matched = fixture.rpc.lookup("run", "").await.expect("matched");
    assert_eq!(matched.dictionaries[0].entries.len(), 1);
    assert!(matched.similar.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lookup_selects_one_dictionary_or_all_and_rejects_unknown_ids() {
    let fixture = fixture().await;
    let french = seed_source(
        &fixture,
        "fr",
        &[
            ("shared", None, "partage"),
            ("00-database-short", None, "metadata"),
        ],
        true,
        true,
        false,
    )
    .await;
    let german = seed_source(
        &fixture,
        "de",
        &[("shared", None, "geteilt")],
        true,
        false,
        false,
    )
    .await;

    let all = fixture.rpc.lookup("shared", "").await.expect("all");
    assert_eq!(all.dictionaries.len(), 2);
    let all_french = all
        .dictionaries
        .iter()
        .find(|item| item.dictionary == french)
        .expect("French result");
    assert_eq!(all_french.entries[0].body, "partage");
    let all_german = all
        .dictionaries
        .iter()
        .find(|item| item.dictionary == german)
        .expect("German result");
    assert_eq!(all_german.entries[0].body, "geteilt");

    let only_french = fixture
        .rpc
        .lookup("shared", &french)
        .await
        .expect("one dictionary");
    assert_eq!(only_french.dictionaries.len(), 1);
    assert_eq!(only_french.dictionaries[0].dictionary, french);
    assert_eq!(only_french.dictionaries[0].entries[0].body, "partage");

    let unknown = fixture
        .rpc
        .lookup("shared", "reader-dict-monolingual:missing")
        .await
        .expect_err("unknown dictionary");
    assert_eq!(unknown.code, connectrpc::ErrorCode::NotFound);
    let malformed = fixture
        .rpc
        .lookup("shared", "not-an-id")
        .await
        .expect_err("malformed dictionary");
    assert_eq!(malformed.code, connectrpc::ErrorCode::NotFound);

    let metadata = fixture
        .rpc
        .lookup("00-database-short", "")
        .await
        .expect("metadata word");
    for dictionary in &metadata.dictionaries {
        assert!(dictionary.entries.is_empty());
    }
    assert!(metadata.similar.is_empty());
    let typo = fixture
        .rpc
        .lookup("00-database-shor", "")
        .await
        .expect("metadata typo");
    assert!(typo.similar.is_empty());
    let suggestions = fixture
        .rpc
        .suggest("00", "")
        .await
        .expect("metadata prefix");
    assert!(suggestions.words.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn suggest_limits_to_eight_and_treats_wildcards_literally() {
    let fixture = fixture().await;
    seed_source(
        &fixture,
        "one",
        &[
            ("a%b", None, "percent"),
            ("a_b", None, "underscore"),
            ("axb", None, "letter"),
            ("run", Some("Run"), "one"),
            ("runa", None, "two"),
            ("runb", None, "three"),
            ("runc", None, "four"),
            ("rund", None, "five"),
            ("rune", None, "six"),
            ("runf", None, "seven"),
            ("rung", None, "eight"),
            ("runh", None, "nine"),
            ("runi", None, "ten"),
        ],
        true,
        true,
        false,
    )
    .await;
    let percent = fixture.rpc.suggest("a%", "").await.expect("percent");
    assert_eq!(percent.words, vec!["a%b".to_owned()]);
    let underscore = fixture.rpc.suggest("a_", "").await.expect("underscore");
    assert_eq!(underscore.words, vec!["a_b".to_owned()]);
    let runs = fixture.rpc.suggest("run", "").await.expect("run prefix");
    assert_eq!(runs.words.len(), MAX_SUGGESTIONS);
    let mut unique = runs.words.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), MAX_SUGGESTIONS);
    assert_eq!(runs.words[0], "Run");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn partly_indexed_and_unreadable_dictionaries_keep_other_results() {
    let fixture = fixture().await;
    let good = seed_source(
        &fixture,
        "good",
        &[("word", None, "ok")],
        true,
        false,
        false,
    )
    .await;
    let part = seed_source(
        &fixture,
        "part",
        &[("word", None, "partial")],
        false,
        false,
        false,
    )
    .await;
    let bad = seed_source(
        &fixture,
        "bad",
        &[("word", None, "bad")],
        true,
        false,
        false,
    )
    .await;
    let bad_content = fixture
        .dir
        .path()
        .join("reader-dict")
        .join("bad")
        .join("seed.dict");
    std::fs::write(&bad_content, [0xff, 0xfe, 0xfd]).expect("write invalid content");

    let answer = fixture.rpc.lookup("word", "").await.expect("lookup");
    assert_eq!(answer.dictionaries.len(), 3);
    let good_answer = answer
        .dictionaries
        .iter()
        .find(|item| item.dictionary == good)
        .expect("good dictionary");
    assert_eq!(good_answer.entries[0].body, "ok");
    assert_eq!(
        good_answer.problem.as_known(),
        Some(public_proto::LookupProblem::Unspecified)
    );
    let part_answer = answer
        .dictionaries
        .iter()
        .find(|item| item.dictionary == part)
        .expect("partial dictionary");
    assert_eq!(part_answer.entries[0].body, "partial");
    assert_eq!(
        part_answer.problem.as_known(),
        Some(public_proto::LookupProblem::Indexing)
    );
    let bad_answer = answer
        .dictionaries
        .iter()
        .find(|item| item.dictionary == bad)
        .expect("bad dictionary");
    assert!(bad_answer.entries.is_empty());
    assert_eq!(
        bad_answer.problem.as_known(),
        Some(public_proto::LookupProblem::Unreadable)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn entries_over_the_byte_limit_are_reported_as_truncated() {
    let fixture = fixture().await;
    let body = "x".repeat(800 * 1024);
    let first = seed_source(&fixture, "a", &[("word", None, &body)], true, false, false).await;
    let second = seed_source(&fixture, "b", &[("word", None, &body)], true, false, false).await;
    let third = seed_source(&fixture, "c", &[("word", None, &body)], true, false, false).await;

    let all = fixture.rpc.lookup("word", "").await.expect("lookup");
    assert_eq!(all.dictionaries.len(), 3);
    for (id, expected_entries, expected_truncated) in
        [(&first, 1, false), (&second, 1, false), (&third, 0, true)]
    {
        let answer = all
            .dictionaries
            .iter()
            .find(|item| &item.dictionary == id)
            .expect("dictionary answer");
        assert_eq!(answer.entries.len(), expected_entries, "{id}");
        assert_eq!(answer.truncated, expected_truncated, "{id}");
    }

    let alone = fixture
        .rpc
        .lookup("word", &third)
        .await
        .expect("third alone");
    let answer = &alone.dictionaries[0];
    assert_eq!(answer.entries.len(), 1);
    assert_eq!(answer.entries[0].body, body);
    assert!(!answer.truncated);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dictionary_updated_and_one_deleted_between_lookups() {
    let fixture = fixture().await;
    let one = seed_source(
        &fixture,
        "one",
        &[("word", None, "old body")],
        true,
        false,
        false,
    )
    .await;
    let two = seed_source(
        &fixture,
        "two",
        &[("word", None, "second body")],
        true,
        false,
        false,
    )
    .await;
    let first = fixture.rpc.lookup("word", "").await.expect("first lookup");
    assert_eq!(first.dictionaries.len(), 2);

    seed_source(
        &fixture,
        "one",
        &[("word", None, "a much longer updated body")],
        true,
        false,
        false,
    )
    .await;
    let two_id: crate::dictionary::DictionaryId = two.parse().expect("dictionary id");
    fixture
        .service
        .delete(&two_id)
        .await
        .expect("delete dictionary");
    fixture.reload().await;

    let second = fixture.rpc.lookup("word", "").await.expect("second lookup");
    assert_eq!(second.dictionaries.len(), 1);
    assert_eq!(second.dictionaries[0].dictionary, one);
    assert_eq!(
        second.dictionaries[0].entries[0].body,
        "a much longer updated body"
    );
    let deleted = fixture
        .rpc
        .lookup("word", &two)
        .await
        .expect_err("deleted dictionary");
    assert_eq!(deleted.code, connectrpc::ErrorCode::NotFound);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_id_and_invalid_input_fail_like_the_contract() {
    let fixture = fixture().await;
    seed_source(
        &fixture,
        "one",
        &[("word", None, "body")],
        true,
        false,
        false,
    )
    .await;
    let unknown = fixture
        .rpc
        .lookup("word", "reader-dict-monolingual:missing")
        .await
        .expect_err("unknown id");
    assert_eq!(unknown.code, connectrpc::ErrorCode::NotFound);
    let empty = fixture.rpc.lookup("", "").await.expect_err("empty word");
    assert_eq!(empty.code, connectrpc::ErrorCode::InvalidArgument);
    let long = "a".repeat(MAX_WORD_BYTES + 1);
    let long_word = fixture.rpc.lookup(&long, "").await.expect_err("long word");
    assert_eq!(long_word.code, connectrpc::ErrorCode::InvalidArgument);
    let empty_prefix = fixture.rpc.suggest("", "").await.expect_err("empty prefix");
    assert_eq!(empty_prefix.code, connectrpc::ErrorCode::InvalidArgument);
    let long_prefix = fixture
        .rpc
        .suggest(&long, "")
        .await
        .expect_err("long prefix");
    assert_eq!(long_prefix.code, connectrpc::ErrorCode::InvalidArgument);
    let unknown_suggest = fixture
        .rpc
        .suggest("wo", "reader-dict-monolingual:missing")
        .await
        .expect_err("unknown dictionary prefix");
    assert_eq!(unknown_suggest.code, connectrpc::ErrorCode::NotFound);
}

async fn arm_wifi(harness: &mut DeviceRuntimeHarness, mode: WifiMode) {
    harness.context.settings.wifi = mode;
    harness.context.wifi_session.set_mode(mode).await;
    harness
        .context
        .device
        .wifi_manager_for_test()
        .set_network_info(Ok(Some(NetworkInfo {
            ip: "127.0.0.1".parse().unwrap(),
            essid: Essid::new("test"),
        })));
}

async fn start_listener(harness: &mut DeviceRuntimeHarness) {
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        turn_on(hub, context, "127.0.0.1:0".parse().unwrap(), true)
    })
    .expect("turn on companion");
    for _ in 0..100 {
        crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            crate::api::handle_event(&Event::Api, hub, bus, rq, context, runtime)
        });
        if harness.context.api.pending_start.is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("listener start did not finish");
}

async fn http_exchange(addr: SocketAddr, request: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write request");
    let mut buffer = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut buffer))
        .await
        .expect("response timed out")
        .expect("read response");
    String::from_utf8_lossy(&buffer).into_owned()
}

async fn lookup_call(
    addr: SocketAddr,
    authorization: Option<&str>,
    method: &str,
    payload: &str,
) -> String {
    let port = addr.port();
    let auth = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    http_exchange(
        addr,
        &format!(
            "POST /cadmus.api.public.v1.DictionaryLookup/{method} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lookup_and_suggest_require_pin_and_are_not_on_loopback() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start_listener(&mut harness).await;
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        crate::api::start_private(hub, context)
    });
    let public = harness.context.api.local_addr().expect("public listener");
    let private = harness.context.api.private_addr.expect("private listener");
    let token = harness
        .context
        .api
        .token
        .as_ref()
        .map(|token| token.expose_secret().to_string())
        .expect("companion token");
    let authorization = format!("Bearer {token}");
    let (with_pin, without_pin, on_loopback) = tokio::join!(
        lookup_call(
            public,
            Some(&authorization),
            "LookUp",
            r#"{"word":"flowing"}"#
        ),
        lookup_call(public, None, "LookUp", r#"{"word":"flowing"}"#),
        lookup_call(private, None, "LookUp", r#"{"word":"flowing"}"#)
    );
    assert!(with_pin.starts_with("HTTP/1.1 200"), "{with_pin}");
    assert!(without_pin.starts_with("HTTP/1.1 401"), "{without_pin}");
    assert!(on_loopback.starts_with("HTTP/1.1 404"), "{on_loopback}");

    let suggest_pin = lookup_call(
        public,
        Some(&authorization),
        "Suggest",
        r#"{"prefix":"fl"}"#,
    )
    .await;
    assert!(suggest_pin.starts_with("HTTP/1.1 200"), "{suggest_pin}");
    let suggest_loopback = lookup_call(private, None, "Suggest", r#"{"prefix":"fl"}"#).await;
    assert!(
        suggest_loopback.starts_with("HTTP/1.1 404"),
        "{suggest_loopback}"
    );
}
