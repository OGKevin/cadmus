use super::{UPLOAD_TIMEOUT, UploadRpc, UploadSession};
use crate::api::DictionaryLanguages;
use crate::device::DevicePaths as _;
use crate::device::test_harness::DeviceRuntimeHarness;
use crate::device::wifi::{Essid, NetworkInfo};
use crate::dictionary::test_support::dictzip;
use crate::dictionary::upload::{
    MAX_PART_BYTES, MAX_UPLOAD_BYTES, PublishOutcome, StagedFile, UploadFileKind, publish_upload,
};
use crate::settings::WifiMode;
use crate::view::{Event, HubReceiver, HubReceiverExt as _};
use cadmus_api_proto::cadmus::api::public::v1::UploadRefusal as ProtoRefusal;
use connectrpc::ErrorCode;
use secrecy::ExposeSecret;
use std::io::{Cursor, Write as _};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

struct Harness {
    rpc: Arc<UploadRpc>,
    session: Option<UploadSession>,
    dir: TempDir,
    events: HubReceiver,
}

fn harness() -> Harness {
    let dir = TempDir::new().expect("temp dir");
    let (hub, events) = crate::view::hub_channel();
    let (rpc, session) = UploadRpc::for_test(dir.path().to_path_buf(), hub);
    Harness {
        rpc: Arc::new(rpc),
        session: Some(session),
        dir,
        events,
    }
}

fn harness_with_timeout(timeout: Duration) -> Harness {
    let dir = TempDir::new().expect("temp dir");
    let (hub, events) = crate::view::hub_channel();
    let (rpc, session) = UploadRpc::for_test_with_timeout(dir.path().to_path_buf(), hub, timeout);
    Harness {
        rpc: Arc::new(rpc),
        session: Some(session),
        dir,
        events,
    }
}

fn encode_number(mut value: u64) -> String {
    let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut digits = Vec::new();
    loop {
        digits.push(table[(value % 64) as usize] as char);
        value /= 64;
        if value == 0 {
            break;
        }
    }
    digits.into_iter().rev().collect()
}

fn sample_dict_and_index() -> (Vec<u8>, Vec<u8>) {
    let first = b"first definition";
    let second = b"second definition";
    let mut dict = Vec::new();
    dict.extend_from_slice(first);
    dict.push(b'\n');
    let second_offset = dict.len() as u64;
    dict.extend_from_slice(second);
    dict.push(b'\n');
    let mut index = String::new();
    index.push_str(&format!(
        "alpha\t{}\t{}\n",
        encode_number(0),
        encode_number(first.len() as u64)
    ));
    index.push_str(&format!(
        "beta\t{}\t{}\n",
        encode_number(second_offset),
        encode_number(second.len() as u64)
    ));
    (dict, index.into_bytes())
}

fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in entries {
            zip.start_file(*name, options).expect("zip entry");
            zip.write_all(content).expect("zip content");
        }
        zip.finish().expect("finish zip");
    }
    cursor.into_inner()
}

async fn send_file(rpc: &UploadRpc, upload: &str, file: u32, data: &[u8]) {
    let mut offset = 0u64;
    for part in data.chunks(MAX_PART_BYTES as usize) {
        rpc.send_part(upload, file, offset, part)
            .await
            .expect("part");
        offset += part.len() as u64;
    }
}

async fn start_pair(
    harness: &Harness,
    name: &str,
    language: &str,
    dict: &[u8],
    index: &[u8],
) -> String {
    let response = harness
        .rpc
        .start(
            name,
            language,
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::Unspecified);
    let upload = response.upload;
    send_file(&harness.rpc, &upload, 0, dict).await;
    send_file(&harness.rpc, &upload, 1, index).await;
    upload
}

fn hidden_uploads(dict_dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dict_dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(".upload-"))
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default()
}

fn manual_folders(dict_dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dict_dir.join("manual"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn zip_with_dictzip_readme_and_program_publishes_only_the_pair() {
    let mut harness = harness();
    let (dict, index) = sample_dict_and_index();
    let compressed = dictzip(&dict, 4096);
    let archive = zip_bytes(&[
        ("outside/words.dict.dz", &compressed),
        ("outside/words.index", &index),
        ("README.txt", b"read me"),
        ("program.exe", b"not written"),
    ]);
    let response = harness
        .rpc
        .start(
            "My French",
            "fr",
            vec![("dictionary.ZIP".to_owned(), archive.len() as u64)],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::Unspecified);
    assert_eq!(response.max_part_bytes, MAX_PART_BYTES);
    send_file(&harness.rpc, &response.upload, 0, &archive).await;
    let finished = harness.rpc.finish(&response.upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);
    assert_eq!(finished.dictionary, "manual:manual/my-french/my-french");

    let folder = harness.dir.path().join("manual/my-french");
    assert!(folder.join("my-french.dict.dz").is_file());
    assert!(folder.join("my-french.index").is_file());
    assert_eq!(
        std::fs::read_to_string(folder.join("my-french.name")).expect("label"),
        "My French"
    );
    assert!(!folder.join("README.txt").exists());
    assert!(!folder.join("program.exe").exists());
    assert!(hidden_uploads(harness.dir.path()).is_empty());
    let events: Vec<_> = harness
        .events
        .try_iter()
        .map(|message| message.event)
        .collect();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::ReindexDictionaries))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::ReloadDictionaries))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pair_with_uppercase_extensions_is_published() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let response = harness
        .rpc
        .start(
            "Plain",
            "",
            vec![
                ("../Words.INDEX".to_owned(), index.len() as u64),
                ("folder/Words.DICT".to_owned(), dict.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::Unspecified);
    send_file(&harness.rpc, &response.upload, 0, &index).await;
    send_file(&harness.rpc, &response.upload, 1, &dict).await;
    let finished = harness.rpc.finish(&response.upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);
    assert_eq!(finished.dictionary, "manual:manual/plain/plain");
    let folder = harness.dir.path().join("manual/plain");
    assert!(folder.join("plain.dict").is_file());
    assert!(folder.join("plain.index").is_file());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unsupported_extension_is_refused_in_start() {
    let harness = harness();
    let response = harness
        .rpc
        .start("Notes", "", vec![("notes.txt".to_owned(), 4)])
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::FileType);
    assert!(response.upload.is_empty());
    let missing_index = harness
        .rpc
        .start("Missing Index", "", vec![("words.dict".to_owned(), 4)])
        .await
        .expect("start");
    assert!(missing_index.refusal == ProtoRefusal::FileSet);
    assert!(hidden_uploads(harness.dir.path()).is_empty());
    assert!(manual_folders(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renamed_zip_and_dictdz_are_refused_by_content() {
    let harness = harness();
    let archive = harness
        .rpc
        .start("Renamed Zip", "", vec![("archive.zip".to_owned(), 5)])
        .await
        .expect("start");
    assert!(archive.refusal == ProtoRefusal::Unspecified);
    send_file(&harness.rpc, &archive.upload, 0, b"plain").await;
    let finished = harness.rpc.finish(&archive.upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::FileType);
    assert!(manual_folders(harness.dir.path()).is_empty());

    let (_, index) = sample_dict_and_index();
    let pair = harness
        .rpc
        .start(
            "Renamed DZ",
            "",
            vec![
                ("words.dict.dz".to_owned(), 5),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(pair.refusal == ProtoRefusal::Unspecified);
    send_file(&harness.rpc, &pair.upload, 0, b"plain").await;
    send_file(&harness.rpc, &pair.upload, 1, &index).await;
    let finished = harness.rpc.finish(&pair.upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::FileType);
    assert!(hidden_uploads(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn zip_with_two_dictionaries_is_refused() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let (other_dict, other_index) = sample_dict_and_index();
    let archive = zip_bytes(&[
        ("first.dict", &dict),
        ("first.index", &index),
        ("second.dict", &other_dict),
        ("second.index", &other_index),
    ]);
    let response = harness
        .rpc
        .start(
            "Two",
            "",
            vec![("two.zip".to_owned(), archive.len() as u64)],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::Unspecified);
    send_file(&harness.rpc, &response.upload, 0, &archive).await;
    let finished = harness.rpc.finish(&response.upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unreadable);
    assert!(finished.dictionary.is_empty());
    assert!(manual_folders(harness.dir.path()).is_empty());
    assert!(hidden_uploads(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn index_pointing_outside_content_is_refused() {
    let harness = harness();
    let (dict, _) = sample_dict_and_index();
    let mut index = String::new();
    index.push_str(&format!(
        "alpha\t{}\t{}\n",
        encode_number(0),
        encode_number(5)
    ));
    index.push_str(&format!(
        "beta\t{}\t{}\n",
        encode_number(0),
        encode_number(dict.len() as u64 + 10)
    ));
    let upload = start_pair(&harness, "Broken", "", &dict, index.as_bytes()).await;
    let finished = harness.rpc.finish(&upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unreadable);
    assert!(manual_folders(harness.dir.path()).is_empty());
    assert!(hidden_uploads(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hostile_overlong_and_cyrillic_names() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let overlong = "a".repeat(101);
    for name in [
        "",
        "   ",
        "!!!",
        "Bad\nName",
        "Bad\tName",
        "Bad\n",
        overlong.as_str(),
    ] {
        let response = harness
            .rpc
            .start(
                name,
                "",
                vec![
                    ("words.dict".to_owned(), dict.len() as u64),
                    ("words.index".to_owned(), index.len() as u64),
                ],
            )
            .await
            .expect("start");
        assert!(response.refusal == ProtoRefusal::Name, "{name:?}");
    }

    let upload = start_pair(&harness, "../x", "", &dict, &index).await;
    let finished = harness.rpc.finish(&upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);
    assert_eq!(finished.dictionary, "manual:manual/x/x");
    assert!(harness.dir.path().join("manual/x/x.dict").is_file());

    let upload = start_pair(&harness, "Толковый словарь", "", &dict, &index).await;
    let finished = harness.rpc.finish(&upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);
    assert!(
        harness
            .dir
            .path()
            .join("manual/толковый-словарь/толковый-словарь.dict")
            .is_file()
    );
    assert!(
        !manual_folders(harness.dir.path())
            .iter()
            .any(|folder| folder.starts_with('.'))
    );

    let long_name = "অ".repeat(100);
    let slug = crate::dictionary::upload::upload_slug(&long_name);
    assert!(slug.len() <= 128);
    let upload = start_pair(&harness, &long_name, "", &dict, &index).await;
    let finished = harness.rpc.finish(&upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);
    let folder = harness.dir.path().join("manual").join(&slug);
    assert!(folder.join(format!("{slug}.dict")).is_file());
    assert!(folder.join(format!("{slug}.index")).is_file());
    assert!(format!("{slug}.dict").len() <= 255);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn existing_manual_name_or_folder_is_refused() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let upload = start_pair(&harness, "Spanish", "", &dict, &index).await;
    let finished = harness.rpc.finish(&upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);

    for name in ["Spanish", "spanish", "Spanish!"] {
        let response = harness
            .rpc
            .start(
                name,
                "",
                vec![
                    ("words.dict".to_owned(), dict.len() as u64),
                    ("words.index".to_owned(), index.len() as u64),
                ],
            )
            .await
            .expect("start");
        assert!(response.refusal == ProtoRefusal::NameTaken, "{name}");
        assert!(response.upload.is_empty());
    }
    assert_eq!(manual_folders(harness.dir.path()), vec!["spanish"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_offset_and_extra_data_are_invalid_arguments() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let response = harness
        .rpc
        .start(
            "Offset",
            "",
            vec![
                ("words.dict".to_owned(), 6),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    let upload = response.upload;
    harness
        .rpc
        .send_part(&upload, 0, 0, b"abc")
        .await
        .expect("first part");
    let wrong = harness
        .rpc
        .send_part(&upload, 0, 2, b"d")
        .await
        .expect_err("wrong offset");
    assert_eq!(wrong.code, ErrorCode::InvalidArgument);
    let too_much = harness
        .rpc
        .send_part(&upload, 0, 3, b"abcd")
        .await
        .expect_err("more than announced");
    assert_eq!(too_much.code, ErrorCode::InvalidArgument);
    let unknown_file = harness
        .rpc
        .send_part(&upload, 9, 0, b"x")
        .await
        .expect_err("unknown file");
    assert_eq!(unknown_file.code, ErrorCode::InvalidArgument);
    let unknown_upload = harness
        .rpc
        .send_part("missing", 0, 0, b"x")
        .await
        .expect_err("unknown upload");
    assert_eq!(unknown_upload.code, ErrorCode::NotFound);
    let _ = dict;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn announced_total_over_the_limit_is_refused() {
    let harness = harness();
    let response = harness
        .rpc
        .start(
            "Huge",
            "",
            vec![
                ("words.dict".to_owned(), MAX_UPLOAD_BYTES / 2),
                ("words.index".to_owned(), MAX_UPLOAD_BYTES / 2 + 1),
            ],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::TooLarge);
    assert!(response.upload.is_empty());
    assert!(hidden_uploads(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_upload_is_refused_until_the_first_ends() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let upload = start_pair(&harness, "First", "", &dict, &index).await;
    let second = harness
        .rpc
        .start(
            "Second",
            "",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect_err("second upload");
    assert_eq!(second.code, ErrorCode::FailedPrecondition);
    harness.rpc.cancel(&upload).await.expect("cancel");
    let response = harness
        .rpc
        .start(
            "Second",
            "",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start after cancel");
    assert!(response.refusal == ProtoRefusal::Unspecified);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_upload_without_a_part_times_out() {
    assert_eq!(UPLOAD_TIMEOUT, Duration::from_secs(60));
    let harness = harness_with_timeout(Duration::from_millis(50));
    let (dict, index) = sample_dict_and_index();
    let response = harness
        .rpc
        .start(
            "Timeout",
            "",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::Unspecified);
    assert_eq!(hidden_uploads(harness.dir.path()).len(), 1);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    while !hidden_uploads(harness.dir.path()).is_empty() {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let next = harness
        .rpc
        .start(
            "After",
            "",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start after timeout");
    assert!(next.refusal == ProtoRefusal::Unspecified);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn too_little_space_is_refused_in_start() {
    let harness = harness();
    harness.rpc.set_available_space(4);
    let (dict, index) = sample_dict_and_index();
    let response = harness
        .rpc
        .start(
            "Space",
            "",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::InsufficientSpace);
    assert!(hidden_uploads(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_discards_the_staging_files() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let upload = start_pair(&harness, "Cancel", "", &dict, &index).await;
    assert_eq!(hidden_uploads(harness.dir.path()).len(), 1);
    harness.rpc.cancel(&upload).await.expect("cancel");
    assert!(hidden_uploads(harness.dir.path()).is_empty());
    let finished = harness
        .rpc
        .finish(&upload)
        .await
        .expect_err("cancelled upload");
    assert_eq!(finished.code, ErrorCode::NotFound);
    assert!(manual_folders(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_the_session_discards_the_staging_files() {
    let mut harness = harness();
    let (dict, index) = sample_dict_and_index();
    let upload = start_pair(&harness, "Session", "", &dict, &index).await;
    assert_eq!(hidden_uploads(harness.dir.path()).len(), 1);
    harness.session.take();
    assert!(hidden_uploads(harness.dir.path()).is_empty());
    let finished = harness.rpc.finish(&upload).await;
    assert!(finished.is_err());
    assert!(manual_folders(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_the_session_discards_the_staging_files() {
    let mut harness = harness();
    let (dict, index) = sample_dict_and_index();
    let upload = start_pair(&harness, "Session", "", &dict, &index).await;
    assert_eq!(hidden_uploads(harness.dir.path()).len(), 1);
    harness.session.take().expect("session").stop().await;
    assert!(hidden_uploads(harness.dir.path()).is_empty());
    let finished = harness.rpc.finish(&upload).await;
    assert!(finished.is_err());
    assert!(manual_folders(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn leftovers_after_a_crash_are_hidden_then_reconciled() {
    crate::crypto::init_crypto_provider();
    let dir = TempDir::new().expect("temp dir");
    let (dict, index) = sample_dict_and_index();
    let staging = dir.path().join(".upload-crashed");
    std::fs::create_dir_all(&staging).expect("staging");
    std::fs::write(staging.join("evil.index"), &index).expect("index");
    std::fs::write(staging.join("evil.dict"), &dict).expect("dict");

    let mut database = crate::db::Database::new(":memory:")
        .await
        .expect("database");
    database.init_for_test(0).await.expect("migrations");
    let service =
        crate::dictionary::DictionaryService::new(&database, dir.path()).expect("service");
    assert!(service.list_installed().await.expect("list").is_empty());

    crate::dictionary::reconcile_installed_dictionaries(&database, dir.path())
        .await
        .expect("reconcile");
    assert!(!staging.exists());
    assert!(service.list_installed().await.expect("list").is_empty());
    assert!(manual_folders(dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn long_index_lines_and_oversized_entries_are_unreadable() {
    let harness = harness();
    let (dict, _) = sample_dict_and_index();
    let long_word = "a".repeat(5000);
    let long_index = format!("{long_word}\t{}\t{}\n", encode_number(0), encode_number(16));
    let upload = start_pair(&harness, "Long Line", "", &dict, long_index.as_bytes()).await;
    let finished = harness.rpc.finish(&upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unreadable);
    assert!(manual_folders(harness.dir.path()).is_empty());

    let content_len = 1_048_577u64;
    let content = vec![b'a'; content_len as usize];
    let oversized_index = format!(
        "alpha\t{}\t{}\nbeta\t{}\t{}\ngamma\t{}\t{}\n",
        encode_number(0),
        encode_number(16),
        encode_number(0),
        encode_number(content_len),
        encode_number(content_len - 16),
        encode_number(16)
    );
    let upload = start_pair(
        &harness,
        "Huge Entry",
        "",
        &content,
        oversized_index.as_bytes(),
    )
    .await;
    let finished = harness.rpc.finish(&upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unreadable);
    assert!(manual_folders(harness.dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parts_are_flushed_before_send_part_returns() {
    let harness = harness();
    let response = harness
        .rpc
        .start("Flush", "", vec![("words.zip".to_owned(), 5)])
        .await
        .expect("start");
    let upload = response.upload;
    harness
        .rpc
        .send_part(&upload, 0, 0, b"hello")
        .await
        .expect("part");
    let staging = hidden_uploads(harness.dir.path());
    assert_eq!(staging.len(), 1);
    assert_eq!(
        std::fs::metadata(staging[0].join("file-0"))
            .expect("staged file")
            .len(),
        5
    );
    harness.rpc.cancel(&upload).await.expect("cancel");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn aborted_part_is_truncated_before_rewriting() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let response = harness
        .rpc
        .start(
            "Aborted",
            "",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    let upload = response.upload;
    let staging = hidden_uploads(harness.dir.path());
    assert_eq!(staging.len(), 1);
    std::fs::write(
        staging[0].join("file-0"),
        b"aborted bytes that were never acknowledged",
    )
    .expect("aborted part");
    send_file(&harness.rpc, &upload, 0, &dict).await;
    send_file(&harness.rpc, &upload, 1, &index).await;
    let finished = harness.rpc.finish(&upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);
    assert_eq!(
        std::fs::read(harness.dir.path().join("manual/aborted/aborted.dict")).expect("dict"),
        dict
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn finish_task_survives_handler_disconnect() {
    let dir = TempDir::new().expect("temp dir");
    let (hub, mut events) = crate::view::hub_channel();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let languages =
        DictionaryLanguages::new(tx, hub.clone(), crate::device::inhibitor::Inhibitor::noop());
    let (rpc, _session) = UploadRpc::new(dir.path().to_path_buf(), hub, Some(languages));
    let rpc = Arc::new(rpc);
    let (dict, index) = sample_dict_and_index();
    let start = rpc
        .start(
            "Disconnect",
            "es",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(start.refusal == ProtoRefusal::Unspecified);
    send_file(&rpc, &start.upload, 0, &dict).await;
    send_file(&rpc, &start.upload, 1, &index).await;
    let finish_rpc = Arc::clone(&rpc);
    let upload = start.upload.clone();
    let handler = tokio::spawn(async move { finish_rpc.finish(&upload).await });
    let command = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("language command timeout")
        .expect("language command");
    let crate::api::Command::DictionaryLanguage {
        dictionary,
        language,
        reply,
    } = command
    else {
        panic!("unexpected command");
    };
    assert_eq!(dictionary, "manual:manual/disconnect/disconnect");
    assert_eq!(language.as_deref(), Some("es"));
    assert!(
        dir.path()
            .join("manual/disconnect/disconnect.dict")
            .is_file()
    );
    handler.abort();
    let _ = handler.await;
    reply.send(Ok(())).expect("reply");
    let mut reindexed = false;
    let mut reloaded = false;
    while !(reindexed && reloaded) {
        let message = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .expect("event timeout")
            .expect("event");
        match message.event {
            Event::ReindexDictionaries => reindexed = true,
            Event::ReloadDictionaries => reloaded = true,
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn publish_discards_when_session_stops_before_rename() {
    let dir = TempDir::new().expect("temp dir");
    let staging = dir.path().join(".upload-stopped");
    std::fs::create_dir_all(&staging).expect("staging");
    let (dict, index) = sample_dict_and_index();
    let dict_path = staging.join("file-0");
    let index_path = staging.join("file-1");
    std::fs::write(&dict_path, &dict).expect("dict");
    std::fs::write(&index_path, &index).expect("index");
    let files = vec![
        StagedFile {
            kind: UploadFileKind::Dict,
            announced: dict.len() as u64,
            written: dict.len() as u64,
            path: dict_path,
        },
        StagedFile {
            kind: UploadFileKind::Index,
            announced: index.len() as u64,
            written: index.len() as u64,
            path: index_path,
        },
    ];
    let outcome = publish_upload(
        dir.path(),
        &staging,
        "stopped",
        "Stopped",
        &files,
        None,
        || false,
    )
    .await
    .expect("publish");
    assert!(matches!(outcome, PublishOutcome::Discarded));
    assert!(!dir.path().join("manual").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pair_needs_no_extra_space_for_its_uncompressed_content() {
    let harness = harness();
    let first = b"first definition";
    let second = b"second definition";
    let mut content = Vec::new();
    content.extend_from_slice(first);
    content.push(b'\n');
    let second_offset = content.len() as u64;
    content.extend_from_slice(second);
    content.push(b'\n');
    content.extend_from_slice(&vec![b'x'; 1000]);
    let compressed = dictzip(&content, 4096);
    let index = format!(
        "alpha\t{}\t{}\nbeta\t{}\t{}\n",
        encode_number(0),
        encode_number(first.len() as u64),
        encode_number(second_offset),
        encode_number(second.len() as u64)
    );
    let announced = compressed.len() + index.len();
    harness.rpc.set_available_space(announced as u64);
    let response = harness
        .rpc
        .start(
            "Compressed",
            "",
            vec![
                ("words.dict.dz".to_owned(), compressed.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::Unspecified);
    send_file(&harness.rpc, &response.upload, 0, &compressed).await;
    send_file(&harness.rpc, &response.upload, 1, index.as_bytes()).await;
    let finished = harness.rpc.finish(&response.upload).await.expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);
    assert!(
        harness
            .dir
            .path()
            .join("manual/compressed/compressed.dict.dz")
            .is_file()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_folder_name_file_is_ignored_and_survives_delete() {
    let dir = TempDir::new().expect("temp dir");
    let folder = dir.path().join("mydicts");
    std::fs::create_dir_all(&folder).expect("folder");
    let (dict, index) = sample_dict_and_index();
    for stem in ["first", "second"] {
        std::fs::write(folder.join(format!("{stem}.index")), &index).expect("index");
        std::fs::write(folder.join(format!("{stem}.dict")), &dict).expect("dict");
    }
    std::fs::write(folder.join("name.txt"), b"Shared").expect("shared name");
    std::fs::write(folder.join("first.name"), b"First Label").expect("stem name");
    assert_eq!(
        crate::dictionary::upload::read_manual_label(&folder.join("first.index"))
            .await
            .as_deref(),
        Some("First Label")
    );

    let (hub, _events) = crate::view::hub_channel();
    let (rpc, _session) = UploadRpc::for_test(dir.path().to_path_buf(), hub);
    let response = rpc
        .start(
            "Shared",
            "",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(response.refusal == ProtoRefusal::Unspecified);
    rpc.cancel(&response.upload).await.expect("cancel");

    crate::crypto::init_crypto_provider();
    let mut database = crate::db::Database::new(":memory:")
        .await
        .expect("database");
    database.init_for_test(0).await.expect("migrations");
    let service =
        crate::dictionary::DictionaryService::new(&database, dir.path()).expect("service");
    service
        .delete(&crate::dictionary::DictionaryId::Manual {
            path: "mydicts/first".to_owned(),
        })
        .await
        .expect("delete manual");
    assert!(!folder.join("first.index").exists());
    assert!(!folder.join("first.dict").exists());
    assert!(!folder.join("first.name").exists());
    assert_eq!(
        std::fs::read(folder.join("name.txt")).expect("shared name"),
        b"Shared"
    );
    assert!(folder.join("second.index").is_file());
    assert!(folder.join("second.dict").is_file());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_language_is_refused_in_start() {
    let harness = harness();
    let (dict, index) = sample_dict_and_index();
    let error = harness
        .rpc
        .start(
            "Language",
            "garbage-language",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect_err("invalid language");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert!(hidden_uploads(harness.dir.path()).is_empty());
}

async fn arm_wifi(harness: &mut DeviceRuntimeHarness) {
    harness.context.settings.wifi = WifiMode::Auto;
    harness.context.wifi_session.set_mode(WifiMode::Auto).await;
    harness
        .context
        .device
        .wifi_manager_for_test()
        .set_network_info(Ok(Some(NetworkInfo {
            ip: "127.0.0.1".parse().unwrap(),
            essid: Essid::new("test"),
        })));
}

async fn drive_listener_start(harness: &mut DeviceRuntimeHarness) {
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

async fn start_public_listener(harness: &mut DeviceRuntimeHarness) {
    arm_wifi(harness).await;
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        super::super::public::turn_on(hub, context, "127.0.0.1:0".parse().unwrap(), true)
    })
    .expect("turn on");
    drive_listener_start(harness).await;
}

fn base64_encode(bytes: &[u8]) -> String {
    let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(table[(first >> 2) as usize] as char);
        out.push(table[(((first & 3) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(table[(((second & 15) << 2) | (third >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(table[(third & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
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
    tokio::time::timeout(Duration::from_secs(15), stream.read_to_end(&mut response))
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
async fn one_megabyte_part_is_accepted_through_the_listener_with_pin() {
    let mut harness = DeviceRuntimeHarness::new().await;
    let install = TempDir::new().expect("install dir");
    harness.context.device.set_install_root(install.path());
    start_public_listener(&mut harness).await;
    let addr = harness.context.api.local_addr().expect("listener address");
    let token = harness
        .context
        .api
        .token
        .as_ref()
        .expect("token")
        .expose_secret()
        .to_owned();
    let authorization = format!("Bearer {token}");
    let data = vec![b'a'; MAX_PART_BYTES as usize];

    let start_body = serde_json::json!({
        "name": "Big",
        "files": [{"name": "big.zip", "sizeBytes": data.len()}],
    })
    .to_string();
    let start_response = http_post(
        addr,
        "/cadmus.api.public.v1.DictionaryUploads/Start",
        Some(&authorization),
        &start_body,
    )
    .await;
    assert!(
        start_response.starts_with("HTTP/1.1 200"),
        "{start_response}"
    );
    let start_body_text = response_body(&start_response);
    let start_json: serde_json::Value = serde_json::from_str(&start_body_text)
        .unwrap_or_else(|error| panic!("start json {error}: {start_body_text:?}"));
    let upload = start_json["upload"]
        .as_str()
        .unwrap_or_else(|| panic!("upload id missing: {start_json:?}"))
        .to_owned();

    let part_body = serde_json::json!({
        "upload": upload,
        "file": 0,
        "offset": 0,
        "data": base64_encode(&data),
    })
    .to_string();
    let part_response = http_post(
        addr,
        "/cadmus.api.public.v1.DictionaryUploads/SendPart",
        Some(&authorization),
        &part_body,
    )
    .await;
    assert!(
        part_response.starts_with("HTTP/1.1 200"),
        "{}",
        &part_response[..part_response.len().min(400)]
    );

    let dict_dir = harness
        .context
        .device
        .data_path(crate::context::DICTIONARIES_DIRNAME);
    let staging = hidden_uploads(&dict_dir);
    assert_eq!(staging.len(), 1);
    let written = std::fs::metadata(staging[0].join("file-0"))
        .expect("staged part")
        .len();
    assert_eq!(written, data.len() as u64);

    let cancel_body = serde_json::json!({"upload": upload}).to_string();
    let cancel_response = http_post(
        addr,
        "/cadmus.api.public.v1.DictionaryUploads/Cancel",
        Some(&authorization),
        &cancel_body,
    )
    .await;
    assert!(
        cancel_response.starts_with("HTTP/1.1 200"),
        "{cancel_response}"
    );
    assert!(hidden_uploads(&dict_dir).is_empty());
}

async fn drive_request<T>(
    harness: &mut DeviceRuntimeHarness,
    request: impl std::future::Future<Output = T> + Send + 'static,
) -> T
where
    T: Send + 'static,
{
    let request = tokio::spawn(request);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            crate::api::handle_event(&Event::Api, hub, bus, rq, context, runtime)
        });
        if request.is_finished() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    request.await.expect("request panicked")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn language_is_stored_for_spanish_books_and_removed_on_delete() {
    let mut harness = DeviceRuntimeHarness::new().await;
    let dir = TempDir::new().expect("temp dir");
    let dict_dir = dir.path().to_path_buf();
    let languages = DictionaryLanguages::new(
        harness.context.api.tx.clone(),
        harness.hub_tx.clone(),
        Arc::clone(&harness.context.inhibitor),
    );
    let (rpc, _upload_session) = UploadRpc::new(
        dict_dir.clone(),
        harness.hub_tx.clone(),
        Some(languages.clone()),
    );
    let rpc = Arc::new(rpc);
    let (dict, index) = sample_dict_and_index();
    let start = rpc
        .start(
            "Spanish",
            "es-ES",
            vec![
                ("words.dict".to_owned(), dict.len() as u64),
                ("words.index".to_owned(), index.len() as u64),
            ],
        )
        .await
        .expect("start");
    assert!(start.refusal == ProtoRefusal::Unspecified);
    send_file(&rpc, &start.upload, 0, &dict).await;
    send_file(&rpc, &start.upload, 1, &index).await;
    let finish_rpc = Arc::clone(&rpc);
    let upload = start.upload.clone();
    let finished = drive_request(
        &mut harness,
        async move { finish_rpc.finish(&upload).await },
    )
    .await
    .expect("finish");
    assert!(finished.refusal == ProtoRefusal::Unspecified);
    let id = finished.dictionary;
    let stored = harness
        .context
        .settings
        .dictionary
        .languages
        .get(&id)
        .expect("language stored");
    assert_eq!(stored, &vec!["es".to_owned()]);
    assert!(crate::dictionary::language::matches("es", stored));
    assert!(!crate::dictionary::language::matches("en", stored));

    let license = crate::dictionary::source::reader_dict::license::ReaderDictLicense::new(
        &harness.context.database,
        &harness.context.encryption,
    )
    .expect("license");
    let (dictionaries_rpc, _dictionaries_session) =
        super::super::dictionaries::DictionariesRpc::new(
            &harness.context.database,
            harness.context.dictionary_pool(),
            dict_dir.clone(),
            harness.hub_tx.clone(),
            Some(languages),
            license,
        )
        .expect("dictionaries rpc");
    let overview = dictionaries_rpc.overview().await.expect("overview");
    let installed = overview
        .installed
        .iter()
        .find(|entry| entry.id == id)
        .expect("installed dictionary");
    assert_eq!(installed.label, "Spanish");

    let dictionaries_rpc = Arc::new(dictionaries_rpc);
    let delete_rpc = Arc::clone(&dictionaries_rpc);
    let delete_id = id.clone();
    drive_request(
        &mut harness,
        async move { delete_rpc.delete(&delete_id).await },
    )
    .await
    .expect("delete");
    assert!(
        !harness
            .context
            .settings
            .dictionary
            .languages
            .contains_key(&id)
    );
    assert!(!dir.path().join("manual/spanish").exists());
}
