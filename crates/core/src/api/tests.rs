//! API tests: listeners, bearer auth, settings round trips, and static files.

use super::public::{StartError, suspend, turn_off, turn_on};
use super::*;
use crate::device::DeviceHardware as _;
use crate::device::test_harness::DeviceRuntimeHarness;
use crate::device::wifi::{Essid, NetworkInfo};
use crate::device::{DevicePaths, DeviceRuntime};
use crate::document::file_extension::FileExtension;
use crate::settings::WifiMode;
use crate::settings::versioned::SettingsManager;
use crate::version::get_current_version;
#[cfg(feature = "emulator")]
use crate::view::EntryId;
use cadmus_api_proto::cadmus::api::public::v1 as public_proto;
use connectrpc::ConnectError;
use secrecy::ExposeSecret;
use std::future::Future;
use std::time::Duration;
use tokio::sync::oneshot;

fn exposed_token(harness: &DeviceRuntimeHarness) -> Option<String> {
    harness
        .context
        .api
        .token
        .as_ref()
        .map(|token| token.expose_secret().to_string())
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

fn holds_public_api_lease(harness: &DeviceRuntimeHarness) -> bool {
    harness
        .context
        .wifi_session
        .holders()
        .iter()
        .any(|name| name.as_str() == LEASE_NAME)
}

/// Turns Companion on and drives the deferred start. Tests that expect a bound
/// listener read it with `local_addr()`; a failed bind leaves it unset.
async fn start(harness: &mut DeviceRuntimeHarness, addr: SocketAddr) -> Result<(), StartError> {
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        turn_on(hub, context, addr, true)
    })?;
    drive_listener_start(harness).await;
    Ok(())
}

/// Drain until the deferred lease-and-bind start has reported back, whether
/// it bound or failed.
async fn drive_listener_start(harness: &mut DeviceRuntimeHarness) {
    for _ in 0..100 {
        crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_event(&Event::Api, hub, bus, rq, context, runtime)
        });
        if harness.context.api.pending_start.is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("listener start did not finish");
}

/// Poll the main loop until `request` finishes, bounded by one timeout.
async fn drive_request<T>(
    harness: &mut DeviceRuntimeHarness,
    request: impl Future<Output = T> + Send + 'static,
) -> T
where
    T: Send + 'static,
{
    let request = tokio::spawn(request);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_event(&Event::Api, hub, bus, rq, context, runtime)
        });
        if request.is_finished() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "api request did not finish"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    request.await.expect("api request panicked")
}

/// A bearer header derived from `token` by flipping its last digit.
fn wrong_token(token: &str) -> String {
    let mut bytes = token.as_bytes().to_vec();
    let last = bytes.last_mut().expect("token is not empty");
    *last = if *last == b'0' { b'1' } else { b'0' };
    format!(
        "Bearer {}",
        String::from_utf8(bytes).expect("a decimal token stays valid UTF-8")
    )
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_companion_binds_an_ephemeral_port() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Select(EntryId::OpenCompanion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    drive_listener_start(&mut harness).await;
    let port = harness.context.api.local_addr().unwrap().port();
    assert_ne!(port, 0);
    assert!(crate::view::common::locate_by_id(harness.view.as_ref(), ViewId::Companion).is_some());
    assert!(harness.context.api.is_on());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wifi_off_takes_no_lease_and_does_not_listen() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Off).await;
    let error = start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .expect_err("off must refuse");
    assert!(matches!(error, StartError::WifiOff));
    assert!(!holds_public_api_lease(&harness));
    assert!(!harness.context.api.is_on());
    assert!(harness.context.api.local_addr().is_none());
    assert_eq!(harness.context.settings.wifi, WifiMode::Off);
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_companion_with_wifi_off_notifies_instead_of_showing_a_code() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Off).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Select(EntryId::OpenCompanion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    let events = harness.drain_hub();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Notification(crate::view::NotificationEvent::Show(_))
    )));
    assert!(crate::view::common::locate_by_id(harness.view.as_ref(), ViewId::Companion).is_none());
    assert!(harness.context.api.starting_view.is_none());
    assert!(!harness.context.api.is_on());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_acquires_companion_lease() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .expect("auto starts");
    assert!(holds_public_api_lease(&harness));
    assert!(harness.context.api.is_on());
    assert!(harness.context.api.local_addr().is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn always_on_acquires_companion_lease() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::AlwaysOn).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .expect("always on starts");
    assert!(holds_public_api_lease(&harness));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_the_view_stops_the_listener() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Close(ViewId::Companion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    assert!(matches!(outcome, EventOutcome::Continue));
    assert!(!holds_public_api_lease(&harness));
    assert!(!harness.context.api.is_on());
    assert!(tokio::net::TcpStream::connect(addr).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_cancels_the_job_and_drops_the_lease() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    crate::api::shutdown(&mut harness.context).await;
    assert!(!holds_public_api_lease(&harness));
    assert!(!harness.context.api.is_on());
    assert!(tokio::net::TcpStream::connect(addr).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prepare_share_stops_the_listener_and_drops_the_lease() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::PrepareShare, hub, bus, rq, context, runtime)
    });
    assert!(!harness.context.api.is_on());
    assert!(harness.context.api.local_addr().is_none());
    assert!(!holds_public_api_lease(&harness));
    assert!(tokio::net::TcpStream::connect(addr).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_share_closes_the_view() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::PrepareShare, hub, bus, rq, context, runtime)
    });
    let events = harness.drain_hub();
    assert!(!harness.context.api.is_on());
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Close(ViewId::Companion)))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_resume_closes_the_view() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| {
        suspend(context)
    });
    arm_wifi(&mut harness, WifiMode::Off).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::ApiResume, hub, bus, rq, context, runtime)
    });
    let events = harness.drain_hub();
    assert!(!harness.context.api.is_on());
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Notification(crate::view::NotificationEvent::Show(_))
    )));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Close(ViewId::Companion)))
    );
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_companion_replaces_a_running_session() {
    use tokio::io::AsyncReadExt as _;

    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let old = harness.context.api.local_addr().unwrap();
    let (mut old_watch, _) = drive_request(&mut harness, open_watch_until(old, "\"status\"")).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Select(EntryId::OpenCompanion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    drive_listener_start(&mut harness).await;
    assert!(harness.context.api.is_on());
    assert!(harness.context.api.local_addr().is_some());
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), old_watch.read_to_end(&mut rest))
        .await
        .expect("the old session's watch did not end")
        .unwrap();
    let rest = String::from_utf8_lossy(&rest);
    assert!(
        rest.contains("\"goodbye\":{\"reason\":\"GOODBYE_REASON_STOPPED\"}"),
        "{rest}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turn_off_then_on_before_the_pending_start_drains_keeps_only_the_new_listener() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        turn_on(hub, context, "127.0.0.1:0".parse().unwrap(), true)
    })
    .unwrap();
    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| {
        turn_off(context, public_proto::GoodbyeReason::Stopped)
    });
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        turn_on(hub, context, "127.0.0.1:0".parse().unwrap(), true)
    })
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Api, hub, bus, rq, context, runtime)
    });
    assert!(harness.context.api.is_on());
    assert!(harness.context.api.local_addr().is_some());
    assert!(holds_public_api_lease(&harness));
}

#[cfg(feature = "emulator")]
fn root_child_ids(harness: &DeviceRuntimeHarness) -> Vec<Id> {
    harness
        .view
        .children()
        .iter()
        .map(|child| child.id())
        .collect()
}

#[cfg(feature = "emulator")]
fn companion_child_ids(harness: &DeviceRuntimeHarness) -> Vec<Id> {
    harness
        .view
        .children()
        .iter()
        .filter(|child| child.view_id() == Some(ViewId::Companion))
        .map(|child| child.id())
        .collect()
}

#[cfg(feature = "emulator")]
/// Replaces the pending start with one whose bind result is a failure on the current generation.
fn stage_failed_start(harness: &mut DeviceRuntimeHarness) {
    drop(harness.context.api.take_pending_start());
    let generation = harness.context.api.begin_start();
    let tx = harness.context.api.sender();
    let (result_tx, result) = oneshot::channel();
    let job = Job::spawn(move |_cancel| async move {
        let _ = result_tx.send(Err(StartError::WifiOff));
        let _ = tx.send(Command::ListenerReady { generation });
    });
    harness.context.api.pending_start = Some(public::PendingStart { job, result });
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn menu_open_pushes_the_starting_view_before_the_listener_binds() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Select(crate::view::EntryId::OpenCompanion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    let starting = harness.context.api.starting_view.expect("starting view");
    assert_eq!(companion_child_ids(&harness), vec![starting]);
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bind_success_swaps_the_starting_view_for_the_running_view() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Select(crate::view::EntryId::OpenCompanion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    let before = root_child_ids(&harness);
    let starting = harness.context.api.starting_view.expect("starting view");
    drive_listener_start(&mut harness).await;
    let after = root_child_ids(&harness);
    let index = before.iter().position(|id| *id == starting).expect("index");
    assert_eq!(after.len(), before.len());
    assert_ne!(after[index], starting);
    assert_eq!(companion_child_ids(&harness), vec![after[index]]);
    assert!(harness.context.api.starting_view.is_none());
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_keeps_the_running_view() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Select(crate::view::EntryId::OpenCompanion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    drive_listener_start(&mut harness).await;
    let running = companion_child_ids(&harness);
    assert_eq!(running.len(), 1);
    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| {
        suspend(context)
    });
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::ApiResume, hub, bus, rq, context, runtime)
    });
    drive_listener_start(&mut harness).await;
    assert_eq!(companion_child_ids(&harness), running);
    assert!(harness.context.api.starting_view.is_none());
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn debug_emulator_start_opens_no_view() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        turn_on_default(hub, context)
    });
    drive_listener_start(&mut harness).await;
    assert!(harness.context.api.is_on());
    assert!(companion_child_ids(&harness).is_empty());
    assert!(harness.context.api.starting_view.is_none());
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_on_the_starting_screen_cancels_the_pending_start() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Select(crate::view::EntryId::OpenCompanion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    assert!(harness.context.api.starting_view.is_some());
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Close(ViewId::Companion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    assert!(harness.context.api.starting_view.is_none());
    assert!(harness.context.api.pending_start.is_none());
    pump(&mut harness, 20).await;
    assert!(!harness.context.api.is_on());
    assert!(harness.context.api.local_addr().is_none());
    assert!(!holds_public_api_lease(&harness));
}

#[cfg(feature = "emulator")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_start_closes_the_starting_screen() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Select(crate::view::EntryId::OpenCompanion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    stage_failed_start(&mut harness);
    drive_listener_start(&mut harness).await;
    let events = harness.drain_hub();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Close(ViewId::Companion)))
    );
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Close(ViewId::Companion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    assert!(harness.context.api.starting_view.is_none());
    assert!(!harness.context.api.is_on());
    assert!(!holds_public_api_lease(&harness));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn suspend_and_resume_keep_the_token() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let token = exposed_token(&harness);
    let addr = harness.context.api.local_addr().unwrap();
    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| {
        suspend(context)
    });
    assert_eq!(exposed_token(&harness), token);
    assert!(harness.context.api.is_on());
    assert!(!holds_public_api_lease(&harness));
    assert!(harness.context.api.local_addr().is_none());
    assert!(tokio::net::TcpStream::connect(addr).await.is_err());
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::ApiResume, hub, bus, rq, context, runtime)
    });
    drive_listener_start(&mut harness).await;
    assert_eq!(exposed_token(&harness), token);
    assert!(holds_public_api_lease(&harness));
    let again = harness.context.api.local_addr().unwrap();
    tokio::net::TcpStream::connect(again).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn companion_keeps_the_device_awake_until_it_stops() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    assert!(!harness.context.inhibitor.sleep_active());
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    assert!(harness.context.inhibitor.sleep_active());
    assert!(super::public::companion_keeps_awake(&harness.context));

    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| {
        suspend(context)
    });
    assert!(!harness.context.inhibitor.sleep_active());
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::ApiResume, hub, bus, rq, context, runtime)
    });
    drive_listener_start(&mut harness).await;
    assert!(harness.context.inhibitor.sleep_active());

    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Close(ViewId::Companion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    assert!(!harness.context.inhibitor.sleep_active());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn companion_starts_without_the_awake_lease_on_a_low_battery() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    harness
        .context
        .device
        .battery()
        .set_capacity(crate::device::inhibitor::INHIBIT_MIN_CAPACITY_PERCENT - 1.0);
    assert!(!harness.context.inhibitor.sleep_active());
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    assert!(harness.context.api.local_addr().is_some());
    assert!(!harness.context.inhibitor.sleep_active());
    assert!(!super::public::companion_keeps_awake(&harness.context));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_and_a_blocked_start_release_the_awake_lease() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    assert!(harness.context.inhibitor.sleep_active());
    crate::api::shutdown(&mut harness.context).await;
    assert!(!harness.context.inhibitor.sleep_active());

    let mut busy = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut busy, WifiMode::Auto).await;
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = taken.local_addr().unwrap();
    start(&mut busy, addr).await.unwrap();
    assert!(busy.context.api.local_addr().is_none());
    assert!(!busy.context.inhibitor.sleep_active());
    assert!(!holds_public_api_lease(&busy));
    drop(taken);
}

type DocumentReply = oneshot::Sender<Result<proto::SettingsDocument, ConnectError>>;

async fn settings_harness() -> DeviceRuntimeHarness {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::AlwaysOn).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    harness
}

async fn settings_call(
    harness: &mut DeviceRuntimeHarness,
    command: impl FnOnce(DocumentReply) -> settings::Command,
) -> Result<proto::SettingsDocument, ConnectError> {
    let (tx, rx) = oneshot::channel();
    harness
        .context
        .api
        .tx
        .send(Command::Settings(command(tx)))
        .unwrap();
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Api, hub, bus, rq, context, runtime)
    });
    rx.await.unwrap()
}

async fn get_settings(
    harness: &mut DeviceRuntimeHarness,
) -> Result<proto::SettingsDocument, ConnectError> {
    settings_call(harness, |reply| settings::Command::Get { reply }).await
}

async fn update_settings(
    harness: &mut DeviceRuntimeHarness,
    request: proto::UpdateSettingsRequest,
) -> Result<proto::SettingsDocument, ConnectError> {
    settings_call(harness, |reply| settings::Command::Update {
        request: Box::new(request),
        reply,
    })
    .await
}

async fn update_settings_saving_to(
    harness: &mut DeviceRuntimeHarness,
    manager: &SettingsManager,
    request: proto::UpdateSettingsRequest,
) -> Result<proto::SettingsDocument, ConnectError> {
    let (tx, rx) = oneshot::channel();
    let mut runtime = DeviceRuntime {
        view: &mut harness.view,
        history: &mut harness.history,
        tasks: &mut harness.tasks,
        updating: &mut harness.updating,
        settings_manager: Some(manager),
        startup_cwd: None,
        background_tasks: None,
    };
    settings::handle(
        settings::Command::Update {
            request: Box::new(request),
            reply: tx,
        },
        &harness.hub_tx,
        &mut harness.bus,
        &mut harness.context,
        &mut runtime,
    )
    .await;
    rx.await.unwrap()
}

async fn add_library(
    harness: &mut DeviceRuntimeHarness,
    request: proto::AddLibraryRequest,
) -> Result<proto::SettingsDocument, ConnectError> {
    settings_call(harness, |reply| settings::Command::AddLibrary {
        request,
        reply,
    })
    .await
}

async fn update_library(
    harness: &mut DeviceRuntimeHarness,
    request: proto::UpdateLibraryRequest,
) -> Result<proto::SettingsDocument, ConnectError> {
    settings_call(harness, |reply| settings::Command::UpdateLibrary {
        request,
        reply,
    })
    .await
}

async fn remove_library(
    harness: &mut DeviceRuntimeHarness,
    request: proto::RemoveLibraryRequest,
) -> Result<proto::SettingsDocument, ConnectError> {
    settings_call(harness, |reply| settings::Command::RemoveLibrary {
        request,
        reply,
    })
    .await
}

async fn set_intermission_image(
    harness: &mut DeviceRuntimeHarness,
    request: proto::SetIntermissionImageRequest,
) -> Result<proto::SettingsDocument, ConnectError> {
    settings_call(harness, |reply| settings::Command::SetIntermissionImage {
        request,
        reply,
    })
    .await
}

async fn set_refresh_override(
    harness: &mut DeviceRuntimeHarness,
    request: proto::SetRefreshRateOverrideRequest,
) -> Result<proto::SettingsDocument, ConnectError> {
    settings_call(harness, |reply| settings::Command::SetRefreshRateOverride {
        request,
        reply,
    })
    .await
}

async fn remove_refresh_override(
    harness: &mut DeviceRuntimeHarness,
    request: proto::RemoveRefreshRateOverrideRequest,
) -> Result<proto::SettingsDocument, ConnectError> {
    settings_call(harness, |reply| {
        settings::Command::RemoveRefreshRateOverride { request, reply }
    })
    .await
}

fn sleep_cover_update(sleep_cover: bool) -> proto::UpdateSettingsRequest {
    proto::UpdateSettingsRequest {
        power: buffa::MessageField::some(proto::PowerUpdate {
            sleep_cover: Some(sleep_cover),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn general_of(doc: &proto::SettingsDocument) -> &proto::GeneralSettings {
    doc.general.as_option().expect("general section")
}

fn power_of(doc: &proto::SettingsDocument) -> &proto::PowerSettings {
    doc.power.as_option().expect("power section")
}

fn reader_of(doc: &proto::SettingsDocument) -> &proto::ReaderSettings {
    doc.reader.as_option().expect("reader section")
}

fn intermissions_of(doc: &proto::SettingsDocument) -> &proto::IntermissionSettings {
    doc.intermissions
        .as_option()
        .expect("intermissions section")
}

fn override_of(doc: &proto::SettingsDocument, extension: proto::Extension) -> Option<(u32, u32)> {
    reader_of(doc)
        .refresh_rate_overrides
        .iter()
        .find(|rate| rate.extension.as_known() == Some(extension))
        .map(|rate| (rate.regular, rate.inverted))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reading_the_settings_returns_typed_values() {
    let mut harness = settings_harness().await;
    let doc = get_settings(&mut harness).await.expect("read");
    assert_eq!(
        power_of(&doc).sleep_cover,
        harness.context.settings.sleep_cover
    );
    assert_eq!(
        power_of(&doc).auto_suspend,
        harness.context.settings.auto_suspend
    );
    assert_eq!(
        general_of(&doc).ntp_server,
        harness.context.settings.ntp_server.to_string()
    );
    assert_eq!(
        reader_of(&doc).font_family,
        harness.context.settings.reader.font_family
    );
    assert_eq!(
        doc.libraries.len(),
        harness.context.settings.libraries.len()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn font_family_the_device_does_not_have_is_rejected() {
    let mut harness = settings_harness().await;
    let before = get_settings(&mut harness).await.expect("read");
    let request = proto::UpdateSettingsRequest {
        reader: buffa::MessageField::some(proto::ReaderUpdate {
            font_family: Some("No Such Font".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let error = update_settings(&mut harness, request)
        .await
        .expect_err("unknown font family");
    assert_eq!(error.code, connectrpc::ErrorCode::InvalidArgument);
    let after = get_settings(&mut harness).await.expect("read");
    assert_eq!(after, before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn partial_update_changes_only_auto_suspend() {
    let mut harness = settings_harness().await;
    let before = get_settings(&mut harness).await.expect("read");
    let request = proto::UpdateSettingsRequest {
        power: buffa::MessageField::some(proto::PowerUpdate {
            auto_suspend: Some(7.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    let after = update_settings(&mut harness, request)
        .await
        .expect("partial update");
    assert_eq!(power_of(&after).auto_suspend, 7.0);
    assert_eq!(harness.context.settings.auto_suspend, 7.0);
    assert_eq!(power_of(&after).sleep_cover, power_of(&before).sleep_cover);
    assert_eq!(general_of(&after), general_of(&before));
    assert_eq!(reader_of(&after), reader_of(&before));
    assert_eq!(harness.context.settings.wifi, WifiMode::AlwaysOn);
    assert!(holds_public_api_lease(&harness));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn button_scheme_update_is_stored() {
    let mut harness = settings_harness().await;
    let request = proto::UpdateSettingsRequest {
        general: buffa::MessageField::some(proto::GeneralUpdate {
            button_scheme: Some(buffa::EnumValue::from(proto::ButtonScheme::Inverted)),
            ..Default::default()
        }),
        ..Default::default()
    };
    update_settings(&mut harness, request)
        .await
        .expect("button scheme update");
    assert_eq!(
        harness.context.settings.button_scheme,
        crate::settings::ButtonScheme::Inverted
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn metadata_kinds_list_extension_ids_and_update() {
    let mut harness = settings_harness().await;
    let before = get_settings(&mut harness).await.expect("read");
    let listed: Vec<proto::Extension> = before
        .import
        .as_option()
        .expect("import section")
        .metadata_kinds
        .iter()
        .filter_map(|kind| kind.as_known())
        .collect();
    assert_eq!(
        listed.len(),
        harness.context.settings.import.metadata_kinds.len()
    );
    assert!(listed.iter().all(|kind| {
        FileExtension::try_from(*kind).is_ok_and(|kind| {
            harness
                .context
                .settings
                .import
                .metadata_kinds
                .contains(&kind)
        })
    }));
    let pdf = proto::Extension::EXTENSION_PDF;
    let was_set = listed.contains(&pdf);
    let mut kinds: Vec<proto::Extension> = listed.into_iter().filter(|kind| *kind != pdf).collect();
    if !was_set {
        kinds.push(pdf);
    }
    let request = proto::UpdateSettingsRequest {
        import: buffa::MessageField::some(proto::ImportUpdate {
            metadata_kinds: buffa::MessageField::some(proto::ExtensionSet {
                extensions: kinds.into_iter().map(Into::into).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    update_settings(&mut harness, request)
        .await
        .expect("toggle pdf");
    assert_eq!(
        harness
            .context
            .settings
            .import
            .metadata_kinds
            .contains(&FileExtension::Pdf),
        !was_set
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_invalid_field_rejects_the_whole_request() {
    let mut harness = settings_harness().await;
    let before = get_settings(&mut harness).await.expect("read");
    let auto_share = harness.context.settings.auto_share;
    let request = proto::UpdateSettingsRequest {
        general: buffa::MessageField::some(proto::GeneralUpdate {
            ntp_server: Some("not a host!".into()),
            auto_share: Some(!auto_share),
            ..Default::default()
        }),
        power: buffa::MessageField::some(proto::PowerUpdate {
            auto_suspend: Some(9.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    let error = update_settings(&mut harness, request)
        .await
        .expect_err("invalid hostname rejects the request");
    assert_eq!(error.code, connectrpc::ErrorCode::InvalidArgument);
    let after = get_settings(&mut harness).await.expect("read");
    assert_eq!(after, before);
    assert_ne!(harness.context.settings.auto_suspend, 9.0);
    assert_eq!(harness.context.settings.auto_share, auto_share);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_auto_suspend_alarm_rejects_the_whole_request() {
    let mut harness = settings_harness().await;
    let before = get_settings(&mut harness).await.expect("read");
    harness
        .context
        .device
        .rtc()
        .expect("test RTC")
        .set_fail_set_alarm(true);
    let request = proto::UpdateSettingsRequest {
        power: buffa::MessageField::some(proto::PowerUpdate {
            auto_suspend: Some(9.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    let error = update_settings(&mut harness, request)
        .await
        .expect_err("a refused alarm rejects the request");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
    let after = get_settings(&mut harness).await.expect("read");
    assert_eq!(after, before);
    assert_ne!(harness.context.settings.auto_suspend, 9.0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn negative_durations_are_rejected_without_writing() {
    let mut harness = settings_harness().await;
    let before = get_settings(&mut harness).await.expect("read");
    let request = proto::UpdateSettingsRequest {
        general: buffa::MessageField::some(proto::GeneralUpdate {
            wifi_idle_timeout: Some(-1.0),
            ..Default::default()
        }),
        power: buffa::MessageField::some(proto::PowerUpdate {
            autosleep_grace: Some(-1.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    let error = update_settings(&mut harness, request)
        .await
        .expect_err("negative durations are rejected");
    assert_eq!(error.code, connectrpc::ErrorCode::InvalidArgument);
    let after = get_settings(&mut harness).await.expect("read");
    assert_eq!(after, before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rejected_request_saves_nothing() {
    let mut harness = settings_harness().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = SettingsManager::new(dir.path().to_path_buf(), get_current_version());
    let auto_suspend = harness.context.settings.auto_suspend;
    let request = proto::UpdateSettingsRequest {
        reader: buffa::MessageField::some(proto::ReaderUpdate {
            font_family: Some("No Such Font".into()),
            ..Default::default()
        }),
        power: buffa::MessageField::some(proto::PowerUpdate {
            auto_suspend: Some(7.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    let error = update_settings_saving_to(&mut harness, &manager, request)
        .await
        .expect_err("unknown font family");
    assert_eq!(error.code, connectrpc::ErrorCode::InvalidArgument);
    assert_eq!(harness.context.settings.auto_suspend, auto_suspend);
    assert!(!dir.path().join("Settings").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn accepted_request_saves_settings() {
    let mut harness = settings_harness().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = SettingsManager::new(dir.path().to_path_buf(), get_current_version());
    let request = proto::UpdateSettingsRequest {
        power: buffa::MessageField::some(proto::PowerUpdate {
            auto_suspend: Some(7.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    update_settings_saving_to(&mut harness, &manager, request)
        .await
        .expect("partial update");
    assert!(dir.path().join("Settings").exists());
    let saved = manager.load().await;
    assert_eq!(saved.auto_suspend, 7.0);
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_autosleep_mode_rejects_the_whole_request() {
    let mut harness = settings_harness().await;
    let sysfs =
        crate::context::test_helpers::install_linux_soft_suspend(&mut harness.context).await;
    std::fs::remove_file(sysfs.path().join("autosleep")).expect("remove autosleep node");
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = SettingsManager::new(dir.path().to_path_buf(), get_current_version());
    let auto_suspend = harness.context.settings.auto_suspend;
    let mode = harness.context.settings.autosleep_mode;
    let grace = harness.context.settings.autosleep_grace;
    let request = proto::UpdateSettingsRequest {
        power: buffa::MessageField::some(proto::PowerUpdate {
            autosleep_mode: Some(proto::AutosleepMode::AUTOSLEEP_MODE_FREEZE.into()),
            auto_suspend: Some(7.0),
            ..Default::default()
        }),
        ..Default::default()
    };
    let error = update_settings_saving_to(&mut harness, &manager, request)
        .await
        .expect_err("the device refuses the autosleep mode");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
    assert_eq!(harness.context.settings.auto_suspend, auto_suspend);
    assert_eq!(harness.context.settings.autosleep_mode, mode);
    assert_eq!(harness.context.settings.autosleep_grace, grace);
    assert!(!harness.bus.iter().any(|event| matches!(
        event,
        crate::view::Event::Notification(crate::view::NotificationEvent::Show(_))
    )));
    assert!(!dir.path().join("Settings").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_rate_override_leaves_other_file_types_alone() {
    let mut harness = settings_harness().await;
    let before = get_settings(&mut harness).await.expect("read");
    let doc = set_refresh_override(
        &mut harness,
        proto::SetRefreshRateOverrideRequest {
            extension: proto::Extension::EXTENSION_CBZ.into(),
            regular: 3,
            inverted: 4,
            ..Default::default()
        },
    )
    .await
    .expect("cbz override");
    assert_eq!(
        override_of(&doc, proto::Extension::EXTENSION_CBZ),
        Some((3, 4))
    );
    for extension in [
        proto::Extension::EXTENSION_PDF,
        proto::Extension::EXTENSION_EPUB,
    ] {
        assert_eq!(
            override_of(&doc, extension),
            override_of(&before, extension)
        );
    }

    let doc = remove_refresh_override(
        &mut harness,
        proto::RemoveRefreshRateOverrideRequest {
            extension: proto::Extension::EXTENSION_CBZ.into(),
            ..Default::default()
        },
    )
    .await
    .expect("remove cbz override");
    assert_eq!(override_of(&doc, proto::Extension::EXTENSION_CBZ), None);
    remove_refresh_override(
        &mut harness,
        proto::RemoveRefreshRateOverrideRequest {
            extension: proto::Extension::EXTENSION_CBZ.into(),
            ..Default::default()
        },
    )
    .await
    .expect("removing a missing override is idempotent");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_rate_update_sets_the_global_pair() {
    let mut harness = settings_harness().await;
    let request = proto::UpdateSettingsRequest {
        reader: buffa::MessageField::some(proto::ReaderUpdate {
            refresh_rate_regular: Some(5),
            refresh_rate_inverted: Some(6),
            ..Default::default()
        }),
        ..Default::default()
    };
    let doc = update_settings(&mut harness, request)
        .await
        .expect("global refresh rate");
    assert_eq!(reader_of(&doc).refresh_rate_regular, 5);
    assert_eq!(reader_of(&doc).refresh_rate_inverted, 6);
    assert_eq!(
        harness.context.settings.reader.refresh_rate.global.regular,
        5
    );
    assert_eq!(
        harness.context.settings.reader.refresh_rate.global.inverted,
        6
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_intermission_image_for_suspend_uses_still_image_path() {
    let mut harness = settings_harness().await;
    let image_dir = tempfile::tempdir().unwrap();
    let image = image_dir.path().join("photo.png");
    std::fs::write(&image, b"png-bytes").unwrap();
    let doc = set_intermission_image(
        &mut harness,
        proto::SetIntermissionImageRequest {
            kind: proto::IntermissionKind::INTERMISSION_KIND_SUSPEND.into(),
            image: Some(proto::set_intermission_image_request::Image::Path(
                image.to_string_lossy().into_owned(),
            )),
            ..Default::default()
        },
    )
    .await
    .expect("custom image");
    assert!(intermissions_of(&doc).suspend.as_option().is_some());
    assert_eq!(
        harness.context.settings.intermissions[crate::settings::IntermKind::Suspend],
        crate::settings::IntermissionDisplay::Image(image)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn intermission_fill_color_accepts_rgb() {
    let mut harness = settings_harness().await;
    let request = proto::UpdateSettingsRequest {
        intermissions: buffa::MessageField::some(proto::IntermissionUpdate {
            fill_color: Some("#804020".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let doc = update_settings(&mut harness, request)
        .await
        .expect("fill color");
    assert_eq!(intermissions_of(&doc).fill_color, "#804020");
    assert_eq!(
        harness.context.settings.intermissions.fill_color(),
        crate::color::Color::Rgb(128, 64, 32)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_library_reference_is_rejected() {
    let mut harness = settings_harness().await;
    let books = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    harness.context.settings.libraries = vec![
        crate::settings::LibrarySettings {
            name: "Alpha".to_string(),
            path: books.path().to_path_buf(),
            ..Default::default()
        },
        crate::settings::LibrarySettings {
            name: "Beta".to_string(),
            path: other.path().to_path_buf(),
            ..Default::default()
        },
    ];
    let before = get_settings(&mut harness).await.expect("read");
    let alpha_path = before.libraries[0].path.clone();

    let error = update_library(
        &mut harness,
        proto::UpdateLibraryRequest {
            index: 0,
            path_key: "/stale/path".to_string(),
            name: Some("Stale".to_string()),
            ..Default::default()
        },
    )
    .await
    .expect_err("stale path key");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);

    let error = update_library(
        &mut harness,
        proto::UpdateLibraryRequest {
            index: 99,
            path_key: alpha_path.clone(),
            name: Some("Stale".to_string()),
            ..Default::default()
        },
    )
    .await
    .expect_err("index out of range");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);

    let error = remove_library(
        &mut harness,
        proto::RemoveLibraryRequest {
            index: 0,
            path_key: "/stale/path".to_string(),
            ..Default::default()
        },
    )
    .await
    .expect_err("stale remove");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);

    assert_eq!(harness.context.settings.libraries.len(), 2);
    assert_eq!(harness.context.settings.libraries[0].name, "Alpha");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_add_rejects_files_and_removes_by_index_and_path() {
    let mut harness = settings_harness().await;
    let dir = tempfile::tempdir().unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    let error = add_library(
        &mut harness,
        proto::AddLibraryRequest {
            name: "File".to_string(),
            path: file.path().to_string_lossy().into_owned(),
            ..Default::default()
        },
    )
    .await
    .expect_err("a file is not a library");
    assert_eq!(error.code, connectrpc::ErrorCode::InvalidArgument);

    let count = harness.context.settings.libraries.len();
    let doc = add_library(
        &mut harness,
        proto::AddLibraryRequest {
            name: "Books".to_string(),
            path: dir.path().to_string_lossy().into_owned(),
            ..Default::default()
        },
    )
    .await
    .expect("add library");
    assert_eq!(doc.libraries.len(), count + 1);
    let added = doc.libraries[count].clone();
    assert_eq!(added.name, "Books");

    let doc = remove_library(
        &mut harness,
        proto::RemoveLibraryRequest {
            index: count as u32,
            path_key: added.path,
            ..Default::default()
        },
    )
    .await
    .expect("remove library");
    assert_eq!(doc.libraries.len(), count);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_add_keeps_a_directory_whose_name_is_spaces() {
    let mut harness = settings_harness().await;
    let dir = tempfile::tempdir().unwrap();
    let spaced = dir.path().join(" ");
    std::fs::create_dir(&spaced).unwrap();
    let doc = add_library(
        &mut harness,
        proto::AddLibraryRequest {
            name: "Spaces".to_string(),
            path: spaced.to_string_lossy().into_owned(),
            ..Default::default()
        },
    )
    .await
    .expect("add library");
    let added = doc.libraries.last().expect("added library");
    assert_eq!(added.path, spaced.to_string_lossy().as_ref());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clearing_library_finished_override_inherits_global() {
    let mut harness = settings_harness().await;
    let dir = tempfile::tempdir().unwrap();
    let doc = add_library(
        &mut harness,
        proto::AddLibraryRequest {
            name: "Books".to_string(),
            path: dir.path().to_string_lossy().into_owned(),
            finished: Some(proto::LibraryFinishedAction::LIBRARY_FINISHED_ACTION_CLOSE.into()),
            ..Default::default()
        },
    )
    .await
    .expect("add library");
    let index = doc.libraries.len() - 1;
    assert_eq!(
        doc.libraries[index].finished.as_known(),
        Some(proto::LibraryFinishedAction::LIBRARY_FINISHED_ACTION_CLOSE)
    );
    let path_key = doc.libraries[index].path.clone();

    let doc = update_library(
        &mut harness,
        proto::UpdateLibraryRequest {
            index: index as u32,
            path_key,
            finished: Some(proto::LibraryFinishedAction::LIBRARY_FINISHED_ACTION_INHERIT.into()),
            ..Default::default()
        },
    )
    .await
    .expect("inherit the global finished action");
    assert_eq!(
        doc.libraries[index].finished.as_known(),
        Some(proto::LibraryFinishedAction::LIBRARY_FINISHED_ACTION_INHERIT)
    );
    assert!(harness.context.settings.libraries[index].finished.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn autosleep_fields_are_absent_without_soft_suspend() {
    let mut harness = settings_harness().await;
    let doc = get_settings(&mut harness).await.expect("read");
    assert!(power_of(&doc).autosleep_mode.is_none());
    assert!(power_of(&doc).indicate_autosleep_led.is_none());
    assert!(power_of(&doc).autosleep_grace.is_none());
    assert!(
        doc.available
            .as_option()
            .expect("available section")
            .autosleep_modes
            .is_empty()
    );
    let request = proto::UpdateSettingsRequest {
        power: buffa::MessageField::some(proto::PowerUpdate {
            autosleep_mode: Some(proto::AutosleepMode::AUTOSLEEP_MODE_FREEZE.into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let error = update_settings(&mut harness, request)
        .await
        .expect_err("autosleep is not supported here");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn settings_update_notifies_open_editor() {
    let mut harness = settings_harness().await;
    update_settings(&mut harness, sleep_cover_update(false))
        .await
        .expect("update");
    let notified = harness.drain_hub().into_iter().any(|event| {
        matches!(
            event,
            crate::view::Event::Settings(
                crate::view::settings_editor::SettingsEvent::UpdateValue {
                    kind: crate::view::settings_editor::SettingIdentity::SleepCover,
                    ..
                }
            )
        )
    });
    assert!(
        notified,
        "the open settings editor must receive UpdateValue"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_device_editor_row_maps_to_a_document_field() {
    use crate::view::settings_editor::{SettingIdentity, SettingKind};
    let harness = settings_harness().await;
    #[allow(unused_mut)]
    let mut fields = vec![
        SettingIdentity::Locale,
        SettingIdentity::KeyboardLayout,
        SettingIdentity::WifiIdleTimeout,
        SettingIdentity::AutoShare,
        SettingIdentity::AutoTime,
        SettingIdentity::NtpServer,
        SettingIdentity::ButtonScheme,
        SettingIdentity::AutoFrontlight,
        SettingIdentity::AutoFrontlightBrightness,
        SettingIdentity::AutoFrontlightManualCoordinates,
        SettingIdentity::SettingsRetention,
        SettingIdentity::DbBackupRetention,
        SettingIdentity::StartupMode,
        SettingIdentity::AutoSuspend,
        SettingIdentity::AutoPowerOff,
        SettingIdentity::SleepCover,
        SettingIdentity::AutosleepMode,
        SettingIdentity::IndicateAutosleepLed,
        SettingIdentity::AutosleepGrace,
        SettingIdentity::DitheredKinds,
        SettingIdentity::FontFamily,
        SettingIdentity::FinishedAction,
        SettingIdentity::RefreshRate,
        SettingIdentity::RefreshRateRegular,
        SettingIdentity::RefreshRateInverted,
        SettingIdentity::IntermissionSuspend,
        SettingIdentity::IntermissionPowerOff,
        SettingIdentity::IntermissionShare,
        SettingIdentity::IntermissionFillColor,
        SettingIdentity::LoggingEnabled,
        SettingIdentity::LogLevel,
        SettingIdentity::EnableThirdPartyLog,
        SettingIdentity::ImportSyncMetadata,
        SettingIdentity::MetadataKinds,
        SettingIdentity::AllowedKinds,
    ];
    #[cfg(feature = "tracing")]
    fields.push(SettingIdentity::OtlpEndpoint);
    #[cfg(feature = "profiling")]
    fields.push(SettingIdentity::PyroscopeEndpoint);
    #[cfg(all(feature = "test", feature = "kobo"))]
    fields.extend([
        SettingIdentity::EnableKernLog,
        SettingIdentity::EnableDbusLog,
    ]);
    for row in settings::editor_rows(&harness.context) {
        let identity = row.identity();
        if matches!(
            identity,
            SettingIdentity::ForceFullImport
                | SettingIdentity::LibraryInfo(_)
                | SettingIdentity::LibraryName(_)
                | SettingIdentity::LibraryPath(_)
                | SettingIdentity::LibraryFinishedAction(_)
                | SettingIdentity::RefreshRateByKind(_)
                | SettingIdentity::RefreshRateByKindRegular(_)
                | SettingIdentity::RefreshRateByKindInverted(_)
        ) {
            continue;
        }
        assert!(
            fields.contains(&identity),
            "{identity:?} has no document field"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn settings_rpc_rejects_a_missing_bearer_token() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = exposed_token(&harness).expect("token");
    let wrong = wrong_token(&token);
    let missing = drive_request(&mut harness, async move { http_status(addr, None).await }).await;
    assert!(
        missing.starts_with("HTTP/1.1 401"),
        "missing token status: {missing}"
    );
    let wrong = drive_request(&mut harness, async move {
        http_status(addr, Some(&wrong)).await
    })
    .await;
    assert!(
        wrong.starts_with("HTTP/1.1 401"),
        "wrong token status: {wrong}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn three_bad_bearer_credentials_shut_the_public_listener_down() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = exposed_token(&harness).expect("token");
    for _ in 0..MAX_AUTH_FAILURES {
        let wrong = wrong_token(&token);
        let status = http_status(addr, Some(&wrong)).await;
        assert!(
            status.starts_with("HTTP/1.1 401"),
            "wrong token status: {status}"
        );
    }
    let valid = format!("Bearer {token}");
    let locked = http_status(addr, Some(&valid)).await;
    assert!(
        locked.starts_with("HTTP/1.1 503"),
        "a locked listener rejects even the valid token before the main loop drains: {locked}"
    );
    assert!(harness.context.api.is_on());
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Api, hub, bus, rq, context, runtime)
    });
    assert!(
        harness
            .drain_hub()
            .iter()
            .any(|event| matches!(event, Event::Close(ViewId::Companion))),
        "the lockout closes the companion view"
    );
    assert!(!harness.context.api.is_on());
    assert!(!holds_public_api_lease(&harness));
    assert!(tokio::net::TcpStream::connect(addr).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_successful_request_clears_bad_token_strikes() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let token = exposed_token(&harness).expect("token");
    let addr = harness.context.api.local_addr().unwrap();
    for _ in 0..(MAX_AUTH_FAILURES - 1) {
        let wrong = wrong_token(&token);
        let status = http_status(addr, Some(&wrong)).await;
        assert!(
            status.starts_with("HTTP/1.1 401"),
            "wrong token status: {status}"
        );
    }
    let valid = format!("Bearer {token}");
    let ok = drive_request(&mut harness, async move {
        http_status(addr, Some(&valid)).await
    })
    .await;
    assert!(ok.starts_with("HTTP/1.1 200"), "valid token status: {ok}");
    for _ in 0..(MAX_AUTH_FAILURES - 1) {
        let wrong = wrong_token(&token);
        let status = http_status(addr, Some(&wrong)).await;
        assert!(
            status.starts_with("HTTP/1.1 401"),
            "wrong token status: {status}"
        );
    }
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Api, hub, bus, rq, context, runtime)
    });
    assert!(harness.context.api.is_on());
    assert!(holds_public_api_lease(&harness));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn headerless_requests_do_not_trip_the_lockout() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    for _ in 0..(MAX_AUTH_FAILURES + 3) {
        let missing =
            drive_request(&mut harness, async move { http_status(addr, None).await }).await;
        assert!(
            missing.starts_with("HTTP/1.1 401"),
            "missing token status: {missing}"
        );
    }
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Api, hub, bus, rq, context, runtime)
    });
    assert!(harness.context.api.is_on());
    assert!(holds_public_api_lease(&harness));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bad_token_strikes_survive_suspend_and_resume() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let token = exposed_token(&harness).expect("token");
    let addr = harness.context.api.local_addr().unwrap();
    for _ in 0..(MAX_AUTH_FAILURES - 1) {
        let wrong = wrong_token(&token);
        let status = drive_request(&mut harness, async move {
            http_status(addr, Some(&wrong)).await
        })
        .await;
        assert!(
            status.starts_with("HTTP/1.1 401"),
            "wrong token status: {status}"
        );
    }
    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| {
        suspend(context)
    });
    assert!(!holds_public_api_lease(&harness));
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::ApiResume, hub, bus, rq, context, runtime)
    });
    drive_listener_start(&mut harness).await;
    assert_eq!(exposed_token(&harness), Some(token.clone()));
    let addr = harness.context.api.local_addr().unwrap();
    let wrong = wrong_token(&token);
    let status = http_status(addr, Some(&wrong)).await;
    assert!(
        status.starts_with("HTTP/1.1 401"),
        "wrong token status: {status}"
    );
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Api, hub, bus, rq, context, runtime)
    });
    assert!(
        !harness.context.api.is_on(),
        "the third strike survives resume"
    );
    assert!(!holds_public_api_lease(&harness));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_rebinds_the_address_the_start_asked_for() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    let requested: SocketAddr = "127.0.0.2:0".parse().unwrap();
    start(&mut harness, requested).await.unwrap();
    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| {
        suspend(context)
    });
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::ApiResume, hub, bus, rq, context, runtime)
    });
    drive_listener_start(&mut harness).await;
    assert_eq!(harness.context.api.public_bind, Some(requested));
    assert_eq!(
        harness.context.api.local_addr().unwrap().ip(),
        requested.ip()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sharing_over_usb_stops_the_private_listener() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        super::start_private(hub, context)
    });
    let private = harness.context.api.private_addr.unwrap();
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Share, hub, bus, rq, context, runtime)
    });
    assert!(harness.context.api.private.is_none());
    assert!(harness.context.api.private_addr.is_none());
    assert!(tokio::net::TcpStream::connect(private).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_drain_answers_at_most_the_command_cap() {
    let mut harness = DeviceRuntimeHarness::new().await;
    let sender = harness.context.api.sender();
    let mut answers = Vec::new();
    for _ in 0..(MAX_COMMANDS_PER_DRAIN + 4) {
        let (reply, answer) = oneshot::channel();
        sender
            .send(Command::Status(status::Command::Get { reply }))
            .unwrap();
        answers.push(answer);
    }
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Api, hub, bus, rq, context, runtime)
    });
    let answered = answers
        .iter_mut()
        .filter_map(|answer| answer.try_recv().ok())
        .count();
    assert_eq!(answered, MAX_COMMANDS_PER_DRAIN);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn settings_writes_fail_while_storage_is_shared() {
    let mut harness = settings_harness().await;
    assert!(harness.context.settings.sleep_cover);
    harness.context.shared = true;
    get_settings(&mut harness)
        .await
        .expect("reads still work while storage is shared");
    let error = update_settings(&mut harness, sleep_cover_update(false))
        .await
        .expect_err("shared storage refuses writes");
    assert_eq!(error.code, connectrpc::ErrorCode::Unavailable);
    assert!(harness.context.settings.sleep_cover);
    harness.context.shared = false;
    update_settings(&mut harness, sleep_cover_update(false))
        .await
        .expect("writes resume after the share ends");
    assert!(!harness.context.settings.sleep_cover);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_reports_the_compile_time_version() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let expected = crate::version::get_current_version();
    let body = drive_request(&mut harness, async move {
        http_exchange(
            addr,
            "POST /cadmus.api.public.v1.Status/GetStatus HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        )
        .await
    })
    .await;
    assert!(body.starts_with("HTTP/1.1 200"), "{body}");
    assert!(body.contains("LOCALE_EN"), "{body}");
    assert!(
        body.contains(&format!("\"minor\":\"{}\"", expected.minor()))
            || body.contains(&format!("\"minor\":{}", expected.minor())),
        "{body}"
    );
    if let Some(hash) = expected.hash() {
        assert!(body.contains(&format!("\"commit\":\"{hash}\"")), "{body}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn site_files_need_no_token_and_a_valid_bearer_lists_settings() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    let install = tempfile::tempdir().unwrap();
    harness.context.device.set_install_root(install.path());
    let site = harness.context.device.install_path("website");
    let shared = site.join("_shared/api");
    tokio::fs::create_dir_all(&shared).await.unwrap();
    tokio::fs::write(
        site.join("_redirects"),
        b"/en/api/* /_shared/api/:splat 200\n",
    )
    .await
    .unwrap();
    tokio::fs::write(site.join("hello.txt"), b"guide")
        .await
        .unwrap();
    tokio::fs::write(shared.join("index.html"), b"api-docs")
        .await
        .unwrap();
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let page = http_get(addr, "/hello.txt").await;
    let api = http_get(addr, "/en/api/index.html").await;
    tokio::fs::create_dir_all(site.join("storybook"))
        .await
        .unwrap();
    tokio::fs::write(site.join("storybook/index.html"), b"story")
        .await
        .unwrap();
    let story = http_get(addr, "/storybook/index.html").await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(page.contains("guide"), "{page}");
    assert!(api.starts_with("HTTP/1.1 200"), "{api}");
    assert!(api.contains("api-docs"), "{api}");
    assert!(story.starts_with("HTTP/1.1 404"), "{story}");

    let token = harness
        .context
        .api
        .token
        .as_ref()
        .expect("token")
        .expose_secret()
        .to_string();
    let listed = drive_request(&mut harness, async move {
        http_status(addr, Some(&format!("Bearer {token}"))).await
    })
    .await;
    assert!(listed.starts_with("HTTP/1.1 200"), "{listed}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bare_locale_path_redirects_to_the_companion_page() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    let site = harness.context.device.install_path("website");
    tokio::fs::create_dir_all(site.join("xx/companion"))
        .await
        .unwrap();
    tokio::fs::write(site.join("xx/companion/index.html"), b"companion")
        .await
        .unwrap();
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();

    let home = http_get(addr, "/xx/").await.to_ascii_lowercase();
    assert!(home.starts_with("http/1.1 302"), "{home}");
    assert!(home.contains("location: /xx/companion/"), "{home}");

    let page = http_get(addr, "/xx/companion/").await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(page.contains("companion"), "{page}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gzipped_site_files_are_sent_encoded_or_inflated_by_accept_encoding() {
    use std::io::Write;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    let site = harness.context.device.install_path("website");
    let shared = site.join("_shared/api");
    tokio::fs::create_dir_all(&shared).await.unwrap();
    tokio::fs::write(
        site.join("_redirects"),
        b"/en/api/* /_shared/api/:splat 200\n",
    )
    .await
    .unwrap();
    let page = "<p>api docs</p>".repeat(100);
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(page.as_bytes()).unwrap();
    let compressed = encoder.finish().unwrap();
    tokio::fs::write(shared.join("gzip-only.html.gz"), &compressed)
        .await
        .unwrap();
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();

    async fn raw_get(addr: SocketAddr, accept_encoding: &str, method: &str) -> Vec<u8> {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(
                format!(
                    "{method} /en/api/gzip-only.html HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: {accept_encoding}\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut buf = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut buf))
            .await
            .expect("response read timed out")
            .unwrap();
        buf
    }

    fn split(response: &[u8]) -> (String, &[u8]) {
        let end = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("headers end");
        (
            String::from_utf8_lossy(&response[..end]).to_ascii_lowercase(),
            &response[end + 4..],
        )
    }

    let encoded = raw_get(addr, "gzip, br", "GET").await;
    let (headers, body) = split(&encoded);
    assert!(headers.starts_with("http/1.1 200"), "{headers}");
    assert!(headers.contains("content-encoding: gzip"), "{headers}");
    assert!(headers.contains("vary: accept-encoding"), "{headers}");
    assert!(headers.contains("content-type: text/html"), "{headers}");
    assert!(
        headers.contains(&format!("content-length: {}", compressed.len())),
        "{headers}"
    );
    assert_eq!(body, compressed.as_slice());

    let plain = raw_get(addr, "identity", "GET").await;
    let (headers, body) = split(&plain);
    assert!(headers.starts_with("http/1.1 200"), "{headers}");
    assert!(!headers.contains("content-encoding"), "{headers}");
    assert!(headers.contains("vary: accept-encoding"), "{headers}");
    assert!(
        headers.contains(&format!("content-length: {}", page.len())),
        "{headers}"
    );
    assert_eq!(body, page.as_bytes());

    let head = raw_get(addr, "gzip", "HEAD").await;
    let (headers, body) = split(&head);
    assert!(headers.contains("content-encoding: gzip"), "{headers}");
    assert!(
        headers.contains(&format!("content-length: {}", compressed.len())),
        "{headers}"
    );
    assert!(body.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn openapi_json_is_served_without_a_token() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let response = http_get(addr, "/openapi.json").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(
        response
            .to_ascii_lowercase()
            .contains("content-type: application/json"),
        "{response}"
    );
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .expect("headers end");
    let document: serde_json::Value = serde_json::from_str(body).expect("openapi json");
    assert!(
        document["paths"]
            .get("/cadmus.api.shared.v1.Settings/GetSettings")
            .is_some(),
        "{body}"
    );
    assert!(
        document["paths"]
            .get("/cadmus.api.internal.v1.Placeholder/Ping")
            .is_some(),
        "private RPC missing from the document: {body}"
    );
    assert!(
        document["paths"]
            .get("/cadmus.api.public.v1.Logs/List")
            .is_some(),
        "Companion-only RPC missing from the document: {body}"
    );
    assert!(
        body.contains("Companion-only"),
        "Logs service description does not say Companion-only: {body}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grpc_over_http2_serves_get_status() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let (status, content_type, body_len, grpc_code) =
        drive_request(&mut harness, async move { grpc_status(addr).await }).await;
    assert_eq!(status, 200);
    assert_eq!(content_type, "application/grpc+proto");
    assert!(body_len >= 5, "grpc frame header missing");
    assert_eq!(grpc_code.as_deref(), Some("0"), "grpc-status trailer");
}

/// One gRPC call over cleartext HTTP/2 with prior knowledge. Returns the HTTP
/// status, content type, body length and the `grpc-status` trailer.
async fn grpc_status(addr: SocketAddr) -> (u16, String, usize, Option<String>) {
    let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let (client, connection) = h2::client::handshake(tcp).await.unwrap();
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let mut client = client.ready().await.unwrap();
    let request = http::Request::builder()
        .method(http::Method::POST)
        .uri(format!(
            "http://{addr}/cadmus.api.public.v1.Status/GetStatus"
        ))
        .header(http::header::CONTENT_TYPE, "application/grpc+proto")
        .header("te", "trailers")
        .body(())
        .unwrap();
    let (response, mut send) = client.send_request(request, false).unwrap();
    send.send_data(bytes::Bytes::from_static(&[0, 0, 0, 0, 0]), true)
        .unwrap();
    let response = response.await.unwrap();
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let mut body = response.into_body();
    let mut body_len = 0;
    while let Some(chunk) = body.data().await {
        let chunk = chunk.unwrap();
        body_len += chunk.len();
        let _ = body.flow_control().release_capacity(chunk.len());
    }
    let trailers = body.trailers().await.unwrap();
    let grpc_code = trailers
        .as_ref()
        .and_then(|trailers| trailers.get("grpc-status"))
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    (status, content_type, body_len, grpc_code)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_rpc_is_only_routed_on_the_loopback_listener() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        super::start_private(hub, context)
    });
    let public = harness.context.api.local_addr().unwrap();
    let private = harness.context.api.private_addr.unwrap();
    let token = exposed_token(&harness).expect("token");
    let authorization = format!("Bearer {token}");
    let (on_public, on_private) = tokio::join!(
        private_ping(public, Some(&authorization)),
        private_ping(private, None)
    );
    assert!(on_public.starts_with("HTTP/1.1 404"), "{on_public}");
    assert!(on_private.starts_with("HTTP/1.1 200"), "{on_private}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn logs_are_only_routed_on_the_companion_listener() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        super::start_private(hub, context)
    });
    let public = harness.context.api.local_addr().unwrap();
    let private = harness.context.api.private_addr.unwrap();
    let token = exposed_token(&harness).expect("token");
    let authorization = format!("Bearer {token}");
    let (with_pin, without_pin, on_loopback) = tokio::join!(
        logs_list(public, Some(&authorization)),
        logs_list(public, None),
        logs_list(private, None)
    );
    assert!(with_pin.starts_with("HTTP/1.1 200"), "{with_pin}");
    assert!(without_pin.starts_with("HTTP/1.1 401"), "{without_pin}");
    assert!(on_loopback.starts_with("HTTP/1.1 404"), "{on_loopback}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn summarize_streams_to_done_and_reuses_the_cached_scan() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    let log_id = write_run_log(&harness);
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = exposed_token(&harness).expect("token");
    let authorization = format!("Bearer {token}");

    let (head, body) = logs_summarize(addr, &authorization, log_id).await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let first = summary_messages(&body);
    assert!(
        first.len() > 1,
        "the scan should stream snapshots: {}",
        first.len()
    );
    assert!(first.last().expect("a summary").done);
    let lines = first.last().expect("a summary").lines;

    let (head, body) = logs_summarize(addr, &authorization, log_id).await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let second = summary_messages(&body);
    assert_eq!(second.len(), 1, "an unchanged log comes from the cache");
    assert!(second[0].done);
    assert_eq!(second[0].lines, lines);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn summarize_of_an_unknown_log_is_not_found() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = exposed_token(&harness).expect("token");
    let authorization = format!("Bearer {token}");
    let (head, body) = logs_summarize(addr, &authorization, "no-such-log").await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("not_found"), "{text}");
}

/// Writes a Run log large enough to stream more than one snapshot, and returns
/// the canonical run ID that names it.
fn write_run_log(harness: &DeviceRuntimeHarness) -> &'static str {
    const ID: &str = "01a20edc-8083-75d7-b900-35f14f330c68";
    const LINE: &str = "{\"timestamp\":\"2026-11-25T10:00:00Z\",\"level\":\"INFO\",\"fields\":{\"message\":\"line\"},\"target\":\"cadmus_core::device\"}\n";
    let dir = harness
        .context
        .device
        .data_path(&harness.context.settings.logging.directory);
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("cadmus-{ID}.json"))).unwrap();
    let mut writer = std::io::BufWriter::new(file);
    let mut written = 0usize;
    while written <= 9 * 1024 * 1024 {
        std::io::Write::write_all(&mut writer, LINE.as_bytes()).unwrap();
        written += LINE.len();
    }
    std::io::Write::flush(&mut writer).unwrap();
    ID
}

/// One `cadmus.api.public.v1.Logs/Summarize` call: response head and body.
async fn logs_summarize(addr: SocketAddr, authorization: &str, log_id: &str) -> (String, Vec<u8>) {
    let payload = format!("{{\"logId\":\"{log_id}\"}}");
    let mut request = format!(
        "POST /cadmus.api.public.v1.Logs/Summarize HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/connect+json\r\nConnect-Protocol-Version: 1\r\nAuthorization: {authorization}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        5 + payload.len()
    )
    .into_bytes();
    request.push(0);
    request.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    request.extend_from_slice(payload.as_bytes());
    http_parts(&http_exchange_bytes(addr, &request).await)
}

/// Splits raw response bytes into the header block and the decoded body.
fn http_parts(response: &[u8]) -> (String, Vec<u8>) {
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("response headers");
    let head = String::from_utf8_lossy(&response[..split]).to_string();
    let body = &response[split + 4..];
    let chunked = head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked");
    (
        head,
        if chunked {
            dechunk(body)
        } else {
            body.to_vec()
        },
    )
}

/// Bytes of a chunked HTTP body.
fn dechunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .expect("chunk size line");
        let line = std::str::from_utf8(&body[..line_end]).expect("chunk size");
        let size = usize::from_str_radix(line.split(';').next().unwrap().trim(), 16)
            .expect("chunk size in hex");
        body = &body[line_end + 2..];
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

/// Summaries carried by a Connect server-stream body.
fn summary_messages(body: &[u8]) -> Vec<public_proto::LogSummary> {
    let mut messages = Vec::new();
    let mut at = 0;
    while at + 5 <= body.len() {
        let flags = body[at];
        let len =
            u32::from_be_bytes([body[at + 1], body[at + 2], body[at + 3], body[at + 4]]) as usize;
        let payload = &body[at + 5..at + 5 + len];
        at += 5 + len;
        if flags & 0x02 != 0 {
            break;
        }
        messages.push(
            serde_json::from_slice::<public_proto::LogSummary>(payload)
                .expect("summary JSON message"),
        );
    }
    messages
}

/// Raw response bytes, headers and body.
async fn http_exchange_bytes(addr: SocketAddr, req: &[u8]) -> Vec<u8> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(req).await.unwrap();
    let mut buf = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), stream.read_to_end(&mut buf))
        .await
        .expect("response read timed out")
        .unwrap();
    buf
}

/// `cadmus.api.public.v1.Logs/List`.
async fn logs_list(addr: SocketAddr, authorization: Option<&str>) -> String {
    let auth = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    let port = addr.port();
    http_exchange(
        addr,
        &format!(
            "POST /cadmus.api.public.v1.Logs/List HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\n{auth}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ),
    )
    .await
}

/// `cadmus.api.internal.v1.Placeholder/Ping`, a no-op internal RPC, sent with
/// the bound port as its Host.
async fn private_ping(addr: SocketAddr, authorization: Option<&str>) -> String {
    let auth = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    private_ping_with_headers(addr, &format!("Host: localhost:{}\r\n{auth}", addr.port())).await
}

/// Sends the internal Ping with `headers` in place of the Host line.
async fn private_ping_with_headers(addr: SocketAddr, headers: &str) -> String {
    http_exchange(
        addr,
        &format!(
            "POST /cadmus.api.internal.v1.Placeholder/Ping HTTP/1.1\r\n{headers}Content-Type: application/json\r\nConnect-Protocol-Version: 1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ),
    )
    .await
}

/// Starts the private listener; the harness must outlive the requests.
async fn start_private_listener() -> (DeviceRuntimeHarness, SocketAddr) {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        super::start_private(hub, context)
    });
    let private = harness.context.api.private_addr.unwrap();
    (harness, private)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_listener_accepts_its_loopback_host_names() {
    let (_harness, private) = start_private_listener().await;
    let port = private.port();
    let by_ip = private_ping_with_headers(private, &format!("Host: 127.0.0.1:{port}\r\n")).await;
    let by_name = private_ping_with_headers(private, &format!("Host: localhost:{port}\r\n")).await;
    assert!(by_ip.starts_with("HTTP/1.1 200"), "{by_ip}");
    assert!(by_name.starts_with("HTTP/1.1 200"), "{by_name}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_listener_rejects_foreign_or_portless_hosts() {
    let (_harness, private) = start_private_listener().await;
    let port = private.port();
    for host in [
        format!("evil.example:{port}"),
        "localhost".to_owned(),
        format!("127.0.0.1:{}", port.wrapping_add(1)),
    ] {
        let response = private_ping_with_headers(private, &format!("Host: {host}\r\n")).await;
        assert!(response.starts_with("HTTP/1.1 403"), "{host}: {response}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_listener_rejects_browser_origin() {
    let (_harness, private) = start_private_listener().await;
    let port = private.port();
    let response = private_ping_with_headers(
        private,
        &format!("Host: localhost:{port}\r\nOrigin: http://evil.example\r\n"),
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_listener_rejects_http1_without_host() {
    let (_harness, private) = start_private_listener().await;
    let response = private_ping_with_headers(private, "").await;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_serves_only_the_internal_placeholder() {
    let (_harness, private) = start_private_listener().await;
    let port = private.port();
    for rpc in [
        "cadmus.api.shared.v1.Status/GetStatus",
        "cadmus.api.shared.v1.Settings/GetSettings",
        "cadmus.api.shared.v1.FileOps/ListDirectory",
        "cadmus.api.shared.v1.Status/GetStatus",
    ] {
        let response = http_exchange(
            private,
            &format!(
                "POST /{rpc} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            ),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 404"), "{rpc}: {response}");
    }
    let response = private_ping_with_headers(private, &format!("Host: localhost:{port}\r\n")).await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
}

#[test]
fn access_log_names_the_router() {
    use std::net::{IpAddr, Ipv4Addr};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Buffer {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let buffer = Buffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .without_time()
        .with_ansi(false)
        .with_writer({
            let buffer = buffer.clone();
            move || buffer.clone()
        })
        .finish();

    tracing::subscriber::with_default(subscriber, || {
        super::serve::log_access(
            super::serve::Scope::Internal,
            &http::Method::POST,
            "/cadmus.api.internal.v1.Placeholder/Ping",
            http::StatusCode::OK,
            Duration::from_millis(2),
            Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7))),
            "cadmus-test/1.0",
        );
    });

    let logged = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    assert!(logged.contains("router=\"internal\""), "{logged}");
    assert!(logged.contains("status=200"), "{logged}");
    assert!(logged.contains("api request"), "{logged}");
    assert!(logged.contains("client_ip=192.0.2.7"), "{logged}");
    assert!(
        logged.contains("user_agent=\"cadmus-test/1.0\""),
        "{logged}"
    );
}

async fn http_get(addr: SocketAddr, path: &str) -> String {
    http_exchange(
        addr,
        &format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"),
    )
    .await
}

async fn http_status(addr: SocketAddr, authorization: Option<&str>) -> String {
    let auth = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    http_exchange(
        addr,
        &format!(
            "POST /cadmus.api.shared.v1.Settings/GetSettings HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\n{auth}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ),
    )
    .await
}

async fn http_exchange(addr: SocketAddr, req: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut buf))
        .await
        .expect("response read timed out")
        .unwrap();
    String::from_utf8_lossy(&buf).to_string()
}

/// Polls the main loop `rounds` times, 10 ms apart, so open requests can finish.
async fn pump(harness: &mut DeviceRuntimeHarness, rounds: usize) {
    for _ in 0..rounds {
        crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            handle_event(&Event::Api, hub, bus, rq, context, runtime)
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A `cadmus.api.public.v1.Status/Watch` request: one empty Connect envelope.
fn watch_request() -> Vec<u8> {
    let mut request = b"POST /cadmus.api.public.v1.Status/Watch HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/connect+json\r\nConnect-Protocol-Version: 1\r\nContent-Length: 7\r\nConnection: close\r\n\r\n".to_vec();
    request.extend_from_slice(&[0, 0, 0, 0, 2]);
    request.extend_from_slice(b"{}");
    request
}

/// Opens a Watch stream and reads until `needle` arrives, leaving the stream open.
async fn open_watch_until(addr: SocketAddr, needle: &str) -> (tokio::net::TcpStream, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(&watch_request()).await.unwrap();
    let mut seen = Vec::new();
    let mut chunk = [0u8; 1024];
    tokio::time::timeout(Duration::from_secs(5), async {
        while !String::from_utf8_lossy(&seen).contains(needle) {
            let read = stream.read(&mut chunk).await.unwrap();
            assert!(read > 0, "watch ended before {needle}");
            seen.extend_from_slice(&chunk[..read]);
        }
    })
    .await
    .expect("watch message timed out");
    (stream, String::from_utf8_lossy(&seen).to_string())
}

/// Polls the main loop until the spawned watch ends, then returns its bytes as text.
async fn finish_watch(
    harness: &mut DeviceRuntimeHarness,
    watch: tokio::task::JoinHandle<Vec<u8>>,
) -> String {
    for _ in 0..300 {
        if watch.is_finished() {
            break;
        }
        pump(harness, 1).await;
    }
    assert!(watch.is_finished(), "watch did not end");
    let bytes = watch.await.unwrap();
    String::from_utf8_lossy(&bytes).to_string()
}

/// `cadmus.api.public.v1.Status/GetStatus`, with no PIN.
async fn status_get(addr: SocketAddr) -> String {
    let port = addr.port();
    http_exchange(
        addr,
        &format!(
            "POST /cadmus.api.public.v1.Status/GetStatus HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ),
    )
    .await
}

/// `cadmus.api.public.v1.Status/CheckPin` with an optional bearer header.
async fn status_check_pin(addr: SocketAddr, authorization: Option<&str>) -> String {
    let auth = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    http_exchange(
        addr,
        &format!(
            "POST /cadmus.api.public.v1.Status/CheckPin HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\n{auth}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_is_only_routed_on_the_companion_listener() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        super::start_private(hub, context)
    });
    let public = harness.context.api.local_addr().unwrap();
    let private = harness.context.api.private_addr.unwrap();
    let (on_public, on_loopback) = drive_request(&mut harness, async move {
        tokio::join!(status_get(public), status_get(private))
    })
    .await;
    assert!(on_public.starts_with("HTTP/1.1 200"), "{on_public}");
    assert!(on_loopback.starts_with("HTTP/1.1 404"), "{on_loopback}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn check_pin_answers_only_for_the_stored_pin() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = exposed_token(&harness).expect("token");
    let valid = format!("Bearer {token}");
    let wrong = wrong_token(&token);
    let (ok, rejected, missing) = drive_request(&mut harness, async move {
        (
            status_check_pin(addr, Some(&valid)).await,
            status_check_pin(addr, Some(&wrong)).await,
            status_check_pin(addr, None).await,
        )
    })
    .await;
    assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
    assert!(rejected.starts_with("HTTP/1.1 401"), "{rejected}");
    assert!(rejected.contains("unauthenticated"), "{rejected}");
    assert!(missing.starts_with("HTTP/1.1 401"), "{missing}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pin_lockout_ends_open_watches_with_pin_lockout() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = exposed_token(&harness).expect("token");
    let request = watch_request();
    let watch = tokio::spawn(async move { http_exchange_bytes(addr, &request).await });
    pump(&mut harness, 30).await;
    for _ in 0..MAX_AUTH_FAILURES {
        let wrong = wrong_token(&token);
        let rejected = drive_request(&mut harness, async move {
            status_check_pin(addr, Some(&wrong)).await
        })
        .await;
        assert!(rejected.starts_with("HTTP/1.1 401"), "{rejected}");
    }
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(&Event::Api, hub, bus, rq, context, runtime)
    });
    assert!(!harness.context.api.is_on());
    let text = finish_watch(&mut harness, watch).await;
    assert!(text.contains("\"status\""), "{text}");
    assert!(
        text.contains("\"goodbye\":{\"reason\":\"GOODBYE_REASON_PIN_LOCKOUT\"}"),
        "{text}"
    );
}

async fn watch_ends_with_goodbye(reason: public_proto::GoodbyeReason, wire_name: &str) {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let request = watch_request();
    let watch = tokio::spawn(async move { http_exchange_bytes(addr, &request).await });
    pump(&mut harness, 30).await;
    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| turn_off(
        context, reason
    ));
    let text = finish_watch(&mut harness, watch).await;
    assert!(text.contains("\"status\""), "{text}");
    let goodbye = format!("\"goodbye\":{{\"reason\":\"{wire_name}\"}}");
    assert!(text.contains(&goodbye), "{text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watch_ends_with_a_goodbye_carrying_each_stop_reason() {
    watch_ends_with_goodbye(
        public_proto::GoodbyeReason::Stopped,
        "GOODBYE_REASON_STOPPED",
    )
    .await;
    watch_ends_with_goodbye(public_proto::GoodbyeReason::Sleep, "GOODBYE_REASON_SLEEP").await;
    watch_ends_with_goodbye(
        public_proto::GoodbyeReason::UsbShare,
        "GOODBYE_REASON_USB_SHARE",
    )
    .await;
    watch_ends_with_goodbye(
        public_proto::GoodbyeReason::OtaHandOff,
        "GOODBYE_REASON_OTA_HAND_OFF",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fifth_watch_is_refused_with_resource_exhausted() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let open = drive_request(&mut harness, async move {
        let mut streams = Vec::new();
        for _ in 0..4 {
            streams.push(open_watch_until(addr, "\"status\"").await);
        }
        streams
    })
    .await;
    assert_eq!(open.len(), 4);
    let request = watch_request();
    let refused = drive_request(&mut harness, async move {
        let bytes = http_exchange_bytes(addr, &request).await;
        String::from_utf8_lossy(&bytes).to_string()
    })
    .await;
    assert!(refused.contains("resource_exhausted"), "{refused}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_removal_keeps_the_selection_valid() {
    let mut harness = settings_harness().await;

    while harness.context.settings.libraries.len() > 1 {
        let doc = get_settings(&mut harness).await.expect("read");
        let last = doc.libraries.len() - 1;
        remove_library(
            &mut harness,
            proto::RemoveLibraryRequest {
                index: last as u32,
                path_key: doc.libraries[last].path.clone(),
                ..Default::default()
            },
        )
        .await
        .expect("trim extra library");
    }

    let doc = get_settings(&mut harness).await.expect("read");
    let error = remove_library(
        &mut harness,
        proto::RemoveLibraryRequest {
            index: 0,
            path_key: doc.libraries[0].path.clone(),
            ..Default::default()
        },
    )
    .await
    .expect_err("removing the only library is rejected");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
    assert_eq!(harness.context.settings.libraries.len(), 1);

    let alpha_dir = tempfile::tempdir().unwrap();
    let beta_dir = tempfile::tempdir().unwrap();
    for (name, dir) in [("Alpha", &alpha_dir), ("Beta", &beta_dir)] {
        add_library(
            &mut harness,
            proto::AddLibraryRequest {
                name: name.to_string(),
                path: dir.path().to_string_lossy().into_owned(),
                ..Default::default()
            },
        )
        .await
        .expect("add library");
    }

    harness.context.settings.selected_library = 2;
    let doc = get_settings(&mut harness).await.expect("read");
    remove_library(
        &mut harness,
        proto::RemoveLibraryRequest {
            index: 0,
            path_key: doc.libraries[0].path.clone(),
            ..Default::default()
        },
    )
    .await
    .expect("remove library below the selection");
    assert_eq!(harness.context.settings.selected_library, 1);

    let library_home = harness.context.library.home.clone();
    let doc = get_settings(&mut harness).await.expect("read");
    let error = remove_library(
        &mut harness,
        proto::RemoveLibraryRequest {
            index: 1,
            path_key: doc.libraries[1].path.clone(),
            ..Default::default()
        },
    )
    .await
    .expect_err("the selected library cannot be removed");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
    assert_eq!(harness.context.settings.selected_library, 1);
    assert_eq!(harness.context.settings.libraries.len(), 2);
    assert_eq!(harness.context.library.home, library_home);

    harness.context.settings.selected_library = 0;
    let doc = get_settings(&mut harness).await.expect("read");
    remove_library(
        &mut harness,
        proto::RemoveLibraryRequest {
            index: 1,
            path_key: doc.libraries[1].path.clone(),
            ..Default::default()
        },
    )
    .await
    .expect("remove a library below the selection");
    assert_eq!(harness.context.settings.selected_library, 0);
    assert_eq!(harness.context.settings.libraries.len(), 1);
}

fn telemetry_of(doc: &proto::SettingsDocument) -> &proto::TelemetrySettings {
    doc.telemetry.as_option().expect("telemetry section")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn logging_toggle_switches_logging_off() {
    let mut harness = settings_harness().await;
    harness.context.settings.logging.enabled = true;
    let request = proto::UpdateSettingsRequest {
        telemetry: buffa::MessageField::some(proto::TelemetryUpdate {
            logging_enabled: Some(false),
            ..Default::default()
        }),
        ..Default::default()
    };
    update_settings(&mut harness, request)
        .await
        .expect("disable logging");
    assert!(!harness.context.settings.logging.enabled);
    let doc = get_settings(&mut harness).await.expect("read");
    assert!(!telemetry_of(&doc).logging_enabled);
}

/// One `cadmus.api.public.v1.Ota` unary call.
async fn ota_call(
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
            "POST /cadmus.api.public.v1.Ota/{method} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
    )
    .await
}

fn ota_json<T: serde::de::DeserializeOwned>(response: &str) -> T {
    let (_, body) = http_parts(response.as_bytes());
    serde_json::from_slice(&body).expect("ota response json")
}

fn ota_state(harness: &DeviceRuntimeHarness, base: Option<http::Uri>) -> super::ota::OtaRpc {
    super::ota::OtaRpc::test(
        harness.context.device.install_dir(),
        crate::github::token_store::TokenStore::new(
            &harness.context.database,
            &harness.context.encryption,
        ),
        harness.context.device.tmp_dir(),
        harness.context.wifi_session.clone(),
        base,
        None,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ota_is_only_routed_on_the_companion_listener() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        super::start_private(hub, context)
    });
    let public = harness.context.api.local_addr().unwrap();
    let private = harness.context.api.private_addr.unwrap();
    let token = exposed_token(&harness).expect("token");
    let authorization = format!("Bearer {token}");
    let (with_pin, without_pin, on_loopback) = tokio::join!(
        ota_call(public, Some(&authorization), "GetSignIn", "{}"),
        ota_call(public, None, "GetSignIn", "{}"),
        ota_call(private, None, "GetSignIn", "{}")
    );
    assert!(with_pin.starts_with("HTTP/1.1 200"), "{with_pin}");
    assert!(without_pin.starts_with("HTTP/1.1 401"), "{without_pin}");
    assert!(on_loopback.starts_with("HTTP/1.1 404"), "{on_loopback}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn openapi_lists_the_ota_service() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let response = http_get(addr, "/openapi.json").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .expect("headers end");
    assert!(
        body.contains("/cadmus.api.public.v1.Ota/GetOverview"),
        "Ota missing from the document: {body}"
    );
    assert!(
        body.contains("/cadmus.api.public.v1.Status/GetStatus"),
        "Status missing from the document: {body}"
    );
}

/// The install directory, and with it the GitHub sign-in file, plus the
/// device-flow override are shared by every harness in the test process.
/// Tests that write either take this lock, so a full-suite run cannot
/// interleave them.
static SHARED_SIGN_IN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_signed_out_overview_returns_only_the_stable_release() {
    use crate::github::test_support::{MockGithub, MockResponse};

    let _shared = SHARED_SIGN_IN.lock().await;
    let harness = DeviceRuntimeHarness::new().await;
    let token_store = crate::github::token_store::TokenStore::new(
        &harness.context.database,
        &harness.context.encryption,
    );
    token_store.delete().await.unwrap();
    let server = MockGithub::start(|target| {
        if target.ends_with("/releases/latest") {
            MockResponse::json(r#"{"tag_name":"v99.0.0","assets":[]}"#)
        } else {
            MockResponse::not_found()
        }
    })
    .await;
    let state = ota_state(&harness, Some(server.base_uri()));
    let overview = state.overview().await.expect("overview");
    assert!(!overview.signed_in);
    assert_eq!(
        overview.installed_version,
        crate::version::get_current_version().to_string()
    );
    assert_eq!(overview.stable.tag, "v99.0.0");
    assert!(!overview.main_branch.is_set());
    assert_eq!(server.requests().len(), 1);

    let error = state
        .pull_requests(1)
        .await
        .expect_err("signed out listing");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_completed_pull_request_build_is_served_from_the_companion_cache() {
    use crate::github::test_support::{MockGithub, MockResponse};

    let _shared = SHARED_SIGN_IN.lock().await;
    let harness = DeviceRuntimeHarness::new().await;
    let token_store = crate::github::token_store::TokenStore::new(
        &harness.context.database,
        &harness.context.encryption,
    );
    token_store
        .save(&secrecy::SecretString::from("test-token".to_owned()))
        .await
        .unwrap();
    let pulls = r#"[{"number":7,"title":"Fix","user":{"login":"octo"},"draft":false,"head":{"sha":"abc1234","repo":{"full_name":"ogkevin/cadmus"}},"base":{"repo":{"full_name":"ogkevin/cadmus"}},"updated_at":"2026-01-01T00:00:00Z","body":"Body","html_url":"https://github.com/ogkevin/cadmus/pull/7","state":"open"}]"#.to_owned();
    let job_name = crate::github::builds::kobo_job_name().to_owned();
    let artifact = cfg_select! {
        feature = "test" => { format!("{}7", crate::github::builds::ARTIFACT_XZ_TEST_PREFIX) }
        _ => { format!("{}7", crate::github::builds::ARTIFACT_XZ_PREFIX) }
    };
    let server = MockGithub::start(move |target| {
        if target.starts_with("/repos/ogkevin/cadmus/pulls?") {
            return MockResponse::json(pulls.clone());
        }
        if target.starts_with("/repos/ogkevin/cadmus/actions/runs?head_sha=") {
            return MockResponse::json(
                r#"{"workflow_runs":[{"name":"Cargo","id":42,"status":"completed","head_sha":"abc1234","updated_at":"2026-01-01T00:00:00Z","head_commit":{"message":"m"}}]}"#,
            );
        }
        if target.ends_with("/jobs?per_page=100") {
            return MockResponse::json(format!(
                r#"{{"jobs":[{{"name":"{job_name}","status":"completed","conclusion":"success","completed_at":"2026-01-01T00:01:00Z","steps":[]}}]}}"#
            ));
        }
        if target.ends_with("/artifacts?per_page=50") {
            return MockResponse::json(format!(
                r#"{{"artifacts":[{{"name":"{artifact}","id":1,"size_in_bytes":10,"expired":false}}]}}"#
            ));
        }
        MockResponse::not_found()
    })
    .await;
    let state = ota_state(&harness, Some(server.base_uri()));

    let page = state.pull_requests(1).await.expect("page");
    assert_eq!(page.pull_requests.len(), 1);
    assert_eq!(
        server.requests().len(),
        1,
        "listing must not resolve Build statuses: {:?}",
        server.requests()
    );

    let first = state
        .build_status(7, "abc1234", false)
        .await
        .expect("first status");
    assert_eq!(first.state.to_i32(), public_proto::BuildState::Ready as i32);
    assert_eq!(first.run_id, 42);
    let after_first = server.requests().len();

    let second = state
        .build_status(7, "abc1234", false)
        .await
        .expect("second status");
    assert_eq!(second, first);
    assert_eq!(
        server.requests().len(),
        after_first,
        "a completed status must come from the cache: {:?}",
        server.requests()
    );

    let forced = state
        .build_status(7, "abc1234", true)
        .await
        .expect("forced status");
    assert_eq!(forced, first);
    assert!(
        server.requests().len() > after_first,
        "force must bypass the completed cache: {:?}",
        server.requests()
    );

    let error = state
        .build_status(7, "abc&event=push", false)
        .await
        .expect_err("non-hex commit");
    assert_eq!(error.code, connectrpc::ErrorCode::InvalidArgument);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rejected_sign_in_is_deleted_and_answered_as_failed_precondition() {
    use crate::github::test_support::{MockGithub, MockResponse};

    let _shared = SHARED_SIGN_IN.lock().await;
    let harness = DeviceRuntimeHarness::new().await;
    let token_store = crate::github::token_store::TokenStore::new(
        &harness.context.database,
        &harness.context.encryption,
    );
    token_store
        .save(&secrecy::SecretString::from("revoked-token".to_owned()))
        .await
        .unwrap();
    let server = MockGithub::start(|_| MockResponse {
        status: 401,
        body: r#"{"message":"Bad credentials"}"#.to_owned(),
        headers: Vec::new(),
    })
    .await;
    let state = ota_state(&harness, Some(server.base_uri()));
    let error = state.pull_requests(1).await.expect_err("revoked token");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
    assert!(
        token_store.load().await.unwrap().is_none(),
        "the rejected sign-in must be deleted"
    );
    let sign_in = state.sign_in().await;
    assert_eq!(
        sign_in.state.to_i32(),
        public_proto::SignInState::SignedOut as i32,
        "a rejected sign-in must report signed out"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_start_sign_in_returns_the_running_sign_in() {
    use crate::device::wifi::WifiSession;
    use crate::github::device_flow::DeviceFlowReport;
    use crate::github::token_store::TokenStore;
    use crate::runtime::Job;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let _shared = SHARED_SIGN_IN.lock().await;
    let harness = DeviceRuntimeHarness::new().await;
    let token_store = TokenStore::new(&harness.context.database, &harness.context.encryption);
    token_store.delete().await.unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    let flow = Arc::new(
        move |_token_store: TokenStore, _wifi: Arc<WifiSession>, sink: super::ota::FlowSink| {
            let flag = Arc::clone(&flag);
            Job::spawn(move |cancel| async move {
                sink(DeviceFlowReport::Started {
                    user_code: "ABCD-1234".to_owned(),
                    verification_uri: "https://github.com/login/device".to_owned(),
                    expires_at: std::time::SystemTime::now() + Duration::from_secs(900),
                });
                cancel.cancelled().await;
                flag.store(true, Ordering::SeqCst);
            })
        },
    );
    let state = super::ota::OtaRpc::test(
        harness.context.device.install_dir(),
        token_store.clone(),
        harness.context.device.tmp_dir(),
        harness.context.wifi_session.clone(),
        None,
        Some(flow),
    );
    let first = state.start_sign_in().await;
    assert_eq!(
        first.state.to_i32(),
        public_proto::SignInState::Pending as i32
    );
    for _ in 0..100 {
        if !state.sign_in().await.user_code.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let second = state.start_sign_in().await;
    assert_eq!(
        second.state.to_i32(),
        public_proto::SignInState::Pending as i32
    );
    assert_eq!(second.user_code, "ABCD-1234");
    assert_eq!(second.verification_uri, "https://github.com/login/device");
    assert!(second.expires_at.is_set());

    drop(state);
    for _ in 0..100 {
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        cancelled.load(Ordering::SeqCst),
        "the flow job must be cancelled"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approval_is_visible_through_get_sign_in() {
    use crate::device::wifi::WifiSession;
    use crate::github::device_flow::DeviceFlowReport;
    use crate::github::token_store::TokenStore;
    use crate::runtime::Job;
    use std::sync::Arc;

    let _shared = SHARED_SIGN_IN.lock().await;
    let harness = DeviceRuntimeHarness::new().await;
    let token_store = TokenStore::new(&harness.context.database, &harness.context.encryption);
    token_store.delete().await.unwrap();
    let flow_token = secrecy::SecretString::from("approved-token".to_owned());
    let flow = Arc::new(
        move |token_store: TokenStore, _wifi: Arc<WifiSession>, sink: super::ota::FlowSink| {
            let token = flow_token.clone();
            Job::spawn(move |_| async move {
                token_store.save(&token).await.expect("save approved token");
                sink(DeviceFlowReport::Approved { token });
            })
        },
    );
    let state = super::ota::OtaRpc::test(
        harness.context.device.install_dir(),
        token_store.clone(),
        harness.context.device.tmp_dir(),
        harness.context.wifi_session.clone(),
        None,
        Some(flow),
    );
    let started = state.start_sign_in().await;
    assert_ne!(
        started.state.to_i32(),
        public_proto::SignInState::SignedOut as i32,
        "the started sign-in must be pending or already approved"
    );
    for _ in 0..100 {
        if state.sign_in().await.state.to_i32() == public_proto::SignInState::SignedIn as i32 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let sign_in = state.sign_in().await;
    assert_eq!(
        sign_in.state.to_i32(),
        public_proto::SignInState::SignedIn as i32
    );
    assert!(token_store.load().await.unwrap().is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_approval_during_the_token_read_is_not_reported_signed_out() {
    use crate::device::wifi::WifiSession;
    use crate::github::device_flow::DeviceFlowReport;
    use crate::github::token_store::TokenStore;
    use crate::runtime::Job;
    use std::sync::{Arc, Mutex};

    let _shared = SHARED_SIGN_IN.lock().await;
    let harness = DeviceRuntimeHarness::new().await;
    let token_store = TokenStore::new(&harness.context.database, &harness.context.encryption);
    token_store.delete().await.unwrap();
    let sinks: Arc<Mutex<Vec<super::ota::FlowSink>>> = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&sinks);
    let flow = Arc::new(
        move |_token_store: TokenStore, _wifi: Arc<WifiSession>, sink: super::ota::FlowSink| {
            captured.lock().unwrap().push(sink);
            Job::spawn(|cancel| async move { cancel.cancelled().await })
        },
    );
    let state = super::ota::OtaRpc::test(
        harness.context.device.install_dir(),
        token_store.clone(),
        harness.context.device.tmp_dir(),
        harness.context.wifi_session.clone(),
        None,
        Some(flow),
    );
    let started = state.start_sign_in().await;
    assert_eq!(
        started.state.to_i32(),
        public_proto::SignInState::Pending as i32
    );
    let sink = sinks.lock().unwrap()[0].clone();

    let reached = Arc::new(tokio::sync::Notify::new());
    let resume = Arc::new(tokio::sync::Semaphore::new(0));
    let reached_hook = Arc::clone(&reached);
    let resume_hook = Arc::clone(&resume);
    state.set_auth_load_hook(Some(move || {
        let reached = Arc::clone(&reached_hook);
        let resume = Arc::clone(&resume_hook);
        async move {
            reached.notify_one();
            let _permit = resume.acquire().await.expect("resume permit");
        }
    }));

    let token = secrecy::SecretString::from("approved-token".to_owned());
    let save_token = token.clone();
    let sign_in = state.sign_in();
    let driver = async {
        reached.notified().await;
        token_store
            .save(&save_token)
            .await
            .expect("save approved token");
        sink(DeviceFlowReport::Approved {
            token: token.clone(),
        });
        resume.add_permits(1);
    };
    let (result, ()) = tokio::join!(sign_in, driver);
    assert_ne!(
        result.state.to_i32(),
        public_proto::SignInState::SignedOut as i32,
        "an approval during the token read must not be reported signed out"
    );
    assert_eq!(
        state.sign_in().await.state.to_i32(),
        public_proto::SignInState::SignedIn as i32
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_delayed_401_keeps_a_newer_saved_token() {
    let _shared = SHARED_SIGN_IN.lock().await;
    let harness = DeviceRuntimeHarness::new().await;
    let token_store = crate::github::token_store::TokenStore::new(
        &harness.context.database,
        &harness.context.encryption,
    );
    token_store.delete().await.unwrap();
    token_store
        .save(&secrecy::SecretString::from("old-token".to_owned()))
        .await
        .unwrap();
    let state = ota_state(&harness, None);
    let used = state.require_token().await.expect("loaded token");

    token_store
        .save(&secrecy::SecretString::from("new-token".to_owned()))
        .await
        .unwrap();
    state.reject_sign_in(&used).await;

    let saved = token_store
        .load()
        .await
        .unwrap()
        .expect("the newer token must survive the delayed 401");
    assert_eq!(saved.expose_secret(), "new-token");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stale_sign_in_report_cannot_replace_the_newer_attempt() {
    use crate::device::wifi::WifiSession;
    use crate::github::device_flow::DeviceFlowReport;
    use crate::github::token_store::TokenStore;
    use crate::runtime::Job;
    use std::sync::{Arc, Mutex};

    let _shared = SHARED_SIGN_IN.lock().await;
    let harness = DeviceRuntimeHarness::new().await;
    let token_store = TokenStore::new(&harness.context.database, &harness.context.encryption);
    token_store.delete().await.unwrap();
    let sinks: Arc<Mutex<Vec<super::ota::FlowSink>>> = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&sinks);
    let flow = Arc::new(
        move |_token_store: TokenStore, _wifi: Arc<WifiSession>, sink: super::ota::FlowSink| {
            captured.lock().unwrap().push(sink);
            Job::spawn(|cancel| async move { cancel.cancelled().await })
        },
    );
    let state = super::ota::OtaRpc::test(
        harness.context.device.install_dir(),
        token_store.clone(),
        harness.context.device.tmp_dir(),
        harness.context.wifi_session.clone(),
        None,
        Some(flow),
    );

    let first = state.start_sign_in().await;
    assert_eq!(
        first.state.to_i32(),
        public_proto::SignInState::Pending as i32
    );
    let sink_a = sinks.lock().unwrap()[0].clone();
    sink_a(DeviceFlowReport::Failed("first flow ended".to_owned()));
    assert_eq!(
        state.sign_in().await.state.to_i32(),
        public_proto::SignInState::Failed as i32
    );

    let second = state.start_sign_in().await;
    assert_eq!(
        second.state.to_i32(),
        public_proto::SignInState::Pending as i32
    );
    let sink_b = sinks.lock().unwrap()[1].clone();
    sink_b(DeviceFlowReport::Started {
        user_code: "NEW-CODE".to_owned(),
        verification_uri: "https://github.com/login/device".to_owned(),
        expires_at: std::time::SystemTime::now() + Duration::from_secs(900),
    });

    sink_a(DeviceFlowReport::Failed("stale".to_owned()));
    let current = state.sign_in().await;
    assert_eq!(
        current.state.to_i32(),
        public_proto::SignInState::Pending as i32
    );
    assert_eq!(current.user_code, "NEW-CODE");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_companion_abandons_a_pending_sign_in() {
    use crate::device::wifi::WifiSession;
    use crate::github::device_flow::DeviceFlowReport;
    use crate::github::token_store::TokenStore;
    use crate::runtime::Job;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let _shared = SHARED_SIGN_IN.lock().await;
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    let token_store = TokenStore::new(&harness.context.database, &harness.context.encryption);
    token_store.delete().await.unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    super::ota::set_flow_override(Some(Arc::new(
        move |_token_store: TokenStore, _wifi: Arc<WifiSession>, sink: super::ota::FlowSink| {
            let flag = Arc::clone(&flag);
            Job::spawn(move |cancel| async move {
                sink(DeviceFlowReport::Started {
                    user_code: "WXYZ-9876".to_owned(),
                    verification_uri: "https://github.com/login/device".to_owned(),
                    expires_at: std::time::SystemTime::now() + Duration::from_secs(900),
                });
                cancel.cancelled().await;
                flag.store(true, Ordering::SeqCst);
            })
        },
    )));
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = exposed_token(&harness).expect("token");
    let authorization = format!("Bearer {token}");
    let response = ota_call(addr, Some(&authorization), "StartSignIn", "{}").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    for _ in 0..100 {
        let polled = ota_call(addr, Some(&authorization), "GetSignIn", "{}").await;
        let sign_in: public_proto::SignIn = ota_json(&polled);
        if !sign_in.user_code.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    crate::poll_parts!(harness, |_hub, _bus, _rq, context, _runtime| turn_off(
        context,
        public_proto::GoodbyeReason::Stopped
    ));
    for _ in 0..100 {
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    super::ota::set_flow_override(None);
    assert!(
        cancelled.load(Ordering::SeqCst),
        "stopping the listener must cancel the flow job"
    );
}

fn install_stable_payload(tag: &str) -> String {
    format!(r#"{{"stable":{{"tag":"{tag}"}}}}"#)
}

async fn request_install(
    addr: SocketAddr,
    authorization: String,
    tag: &'static str,
) -> public_proto::InstallResponse {
    let response = ota_call(
        addr,
        Some(&authorization),
        "Install",
        &install_stable_payload(tag),
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    ota_json::<public_proto::InstallResponse>(&response)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_checks_keep_companion_on_and_success_hands_off_after_the_response() {
    use crate::github::test_support::{MockGithub, MockResponse};

    let server = MockGithub::start(|target| {
        if target.ends_with("/releases/tags/v99") {
            return MockResponse::json(
                r#"{"tag_name":"v99","assets":[{"name":"KoboRoot.tar.xz","browser_download_url":"https://example.invalid/KoboRoot.tar.xz","size":16}]}"#,
            );
        }
        if target.ends_with("/releases/tags/missing") {
            return MockResponse::json(r#"{"tag_name":"missing","assets":[]}"#);
        }
        if target.ends_with("/releases/tags/huge") {
            return MockResponse::json(
                r#"{"tag_name":"huge","assets":[{"name":"KoboRoot.tar.xz","browser_download_url":"https://example.invalid/KoboRoot.tar.xz","size":18446744073709551615}]}"#,
            );
        }
        MockResponse::not_found()
    })
    .await;

    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    harness.context.api.github_api_base = Some(server.base_uri());
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = exposed_token(&harness).expect("token");
    let authorization = format!("Bearer {token}");
    macro_rules! install {
        ($tag:expr) => {
            drive_request(
                &mut harness,
                request_install(addr, authorization.clone(), $tag),
            )
            .await
        };
    }

    harness
        .context
        .device
        .battery()
        .set_capacity(crate::device::inhibitor::INHIBIT_MIN_CAPACITY_PERCENT - 1.0);
    let response = install!("v99");
    assert_eq!(
        response.result.as_known(),
        Some(public_proto::InstallResult::BatteryTooLow)
    );
    assert!(harness.context.api.is_on());
    let polled = ota_call(addr, Some(&authorization), "GetSignIn", "{}").await;
    assert!(polled.starts_with("HTTP/1.1 200"), "{polled}");

    harness.context.device.battery().set_capacity(100.0);
    let ota_view = crate::view::ota::OtaView::new(&mut harness.context).await;
    harness.view.children_mut().push(Box::new(ota_view));
    let response = install!("v99");
    assert_eq!(
        response.result.as_known(),
        Some(public_proto::InstallResult::OtaRunning)
    );
    assert!(harness.context.api.is_on());
    harness
        .view
        .children_mut()
        .retain(|child| !child.is::<crate::view::ota::OtaView>());

    let response = install!("missing");
    assert_eq!(
        response.result.as_known(),
        Some(public_proto::InstallResult::BuildUnavailable)
    );
    assert!(harness.context.api.is_on());

    let response = install!("huge");
    assert_eq!(
        response.result.as_known(),
        Some(public_proto::InstallResult::InsufficientSpace)
    );
    assert!(response.required_bytes > 0);
    assert!(response.available_bytes > 0);
    assert!(harness.context.api.is_on());

    let response = install!("v99");
    assert_eq!(
        response.result.as_known(),
        Some(public_proto::InstallResult::Ok)
    );
    let hand_off = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let events = harness.drain_hub();
            if let Some(event) = events
                .into_iter()
                .find(|event| matches!(event, Event::OtaHandOff(_)))
            {
                break event;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("OtaHandOff event was not published");
    assert!(matches!(
        hand_off,
        Event::OtaHandOff(crate::view::ota::OtaDownloadKind::StableRelease { ref tag }) if tag == "v99"
    ));
    assert!(
        harness.context.api.is_on(),
        "the listener stops only when the hand-off is handled"
    );
    crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
        handle_event(
            &Event::Close(ViewId::Companion),
            hub,
            bus,
            rq,
            context,
            runtime,
        )
    });
    assert!(!harness.context.api.is_on());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_rejects_a_malformed_commit_sha() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let token = format!("Bearer {}", exposed_token(&harness).expect("token"));

    for payload in [
        r#"{"mainBranch":{"runId":1,"headSha":"aaaaaaa\u00e9"}}"#,
        r#"{"pullRequest":{"number":42,"runId":1,"headSha":"zzzzzzzzzz"}}"#,
    ] {
        let authorization = token.clone();
        let response = drive_request(&mut harness, async move {
            ota_call(addr, Some(&authorization), "Install", payload).await
        })
        .await;
        assert!(response.starts_with("HTTP/1.1 400"), "{response}");
        assert!(response.contains("head_sha"), "{response}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_ip_fills_an_address_that_arrived_after_start() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    harness.context.api.public.as_mut().unwrap().ip = None;

    harness
        .context
        .device
        .wifi_manager_for_test()
        .set_network_info(Ok(Some(NetworkInfo {
            ip: "192.168.1.128".parse().unwrap(),
            essid: Essid::new("test"),
        })));
    super::public::refresh_ip(&mut harness.context).await;
    assert_eq!(
        harness.context.api.public.as_ref().unwrap().ip,
        Some("192.168.1.128".parse().unwrap())
    );
}

use crate::view::HubReceiverExt as _;
async fn dictionaries_call(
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
            "POST /cadmus.api.public.v1.Dictionaries/{method} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nConnect-Protocol-Version: 1\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dictionaries_require_the_pin_and_are_only_on_the_companion_listener() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
        super::start_private(hub, context)
    });
    let public = harness.context.api.local_addr().unwrap();
    let private = harness.context.api.private_addr.unwrap();
    let token = exposed_token(&harness).expect("token");
    let authorization = format!("Bearer {token}");
    let (with_pin, without_pin, on_loopback) = tokio::join!(
        dictionaries_call(public, Some(&authorization), "GetOverview", "{}"),
        dictionaries_call(public, None, "GetOverview", "{}"),
        dictionaries_call(private, None, "GetOverview", "{}")
    );
    assert!(with_pin.starts_with("HTTP/1.1 200"), "{with_pin}");
    assert!(without_pin.starts_with("HTTP/1.1 401"), "{without_pin}");
    assert!(on_loopback.starts_with("HTTP/1.1 404"), "{on_loopback}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn openapi_lists_the_dictionaries_service() {
    let mut harness = DeviceRuntimeHarness::new().await;
    arm_wifi(&mut harness, WifiMode::Auto).await;
    start(&mut harness, "127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = harness.context.api.local_addr().unwrap();
    let response = http_get(addr, "/openapi.json").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .expect("headers end");
    assert!(
        body.contains("/cadmus.api.public.v1.Dictionaries/GetOverview"),
        "Dictionaries missing from the document: {body}"
    );
}

struct DictReply {
    status: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl DictReply {
    fn ok(body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            headers: Vec::new(),
            body,
        }
    }
}

async fn spawn_dict_server<F>(handler: F, delay: Duration) -> String
where
    F: Fn(&str, &str) -> DictReply + Send + Sync + 'static,
{
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("dictionary test server");
    let addr = listener.local_addr().expect("test server address");
    let handler = std::sync::Arc::new(handler);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let handler = std::sync::Arc::clone(&handler);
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

fn ranged_dict_reply(body: Vec<u8>, method: &str, request: &str) -> DictReply {
    let total = body.len() as u64;
    if method == "HEAD" {
        return DictReply {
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
    DictReply {
        status: "206 Partial Content",
        headers: vec![(
            "Content-Range".to_owned(),
            format!("bytes {start}-{end}/{total}"),
        )],
        body,
    }
}

fn zip_dict_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write as _;

    let mut bytes = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in entries {
            zip.start_file(*name, options).expect("zip entry");
            zip.write_all(content).expect("zip content");
        }
        zip.finish().expect("finish zip");
    }
    bytes
}

fn reader_dict_entry(key: &str, version: &str) -> crate::dictionary::CatalogueEntry {
    crate::dictionary::CatalogueEntry {
        source: crate::dictionary::SourceId::ReaderDictMonolingual,
        key: key.to_owned(),
        from_lang: key.to_owned(),
        to_lang: key.to_owned(),
        name: Some("French".to_owned()),
        native_name: Some("français".to_owned()),
        words: 100,
        version: version.to_owned(),
        released: Some(1_700_000_000),
    }
}

fn catalogue_handler(
    gets: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> impl Fn(&str, &str) -> DictReply + Send + Sync {
    move |method, request| {
        let first_line = request.lines().next().unwrap_or("");
        if method == "GET" && first_line.starts_with("GET /api/v1/dictionaries ") {
            gets.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return DictReply::ok(
                br#"{"en":{"en":{"formats":"dictorg","updated":"2026-04-01","words":10,"name":"English"}}}"#
                    .to_vec(),
            );
        }
        if method == "GET" && first_line.starts_with("GET /api/v1/prices ") {
            return DictReply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
        }
        DictReply {
            status: "404 Not Found",
            headers: Vec::new(),
            body: Vec::new(),
        }
    }
}

async fn wait_for_catalogue_gets(gets: &std::sync::atomic::AtomicUsize, at_least: usize) {
    for _ in 0..2000 {
        if gets.load(std::sync::atomic::Ordering::SeqCst) >= at_least {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("catalogue was not requested");
}

struct DictHarness {
    rpc: std::sync::Arc<super::dictionaries::DictionariesRpc>,
    session: Option<super::dictionaries::DictionariesSession>,
    service: crate::dictionary::DictionaryService,
    pool: sqlx::SqlitePool,
    dir: tempfile::TempDir,
    /// Holds a database file: connections to an in-memory database fail on a
    /// lock instead of waiting for it, unlike on a device.
    _database_dir: tempfile::TempDir,
    events: crate::view::HubReceiver,
}

async fn dict_harness(reader_url: Option<String>) -> DictHarness {
    dict_harness_with_license(reader_url, &[]).await
}

async fn dict_harness_with_license(reader_url: Option<String>, licensed: &[&str]) -> DictHarness {
    crate::crypto::init_crypto_provider();
    let dir = tempfile::TempDir::new().expect("dictionary temp dir");
    let database_dir = tempfile::TempDir::new().expect("database temp dir");
    let mut database = crate::db::Database::new(database_dir.path().join("library.sqlite"))
        .await
        .expect("database");
    database.init_for_test(0).await.expect("migrations");
    let dictionary_db = crate::dictionary::DictionaryDb::open(":memory:")
        .await
        .expect("dictionary database");
    let service =
        crate::dictionary::DictionaryService::with_base_urls(&database, dir.path(), reader_url)
            .expect("dictionary service")
            .with_buffer_override(crate::memory::BufferPath::InMemory);
    let service = if licensed.is_empty() {
        service
    } else {
        const LICENSE_ORIGIN: &str = "http://reader-dict-license.test";
        let encryption = crate::encryption::Encryption::development();
        let license = crate::dictionary::source::reader_dict::license::ReaderDictLicense::at(
            &database,
            &encryption,
            LICENSE_ORIGIN,
        )
        .expect("license");
        let token = encryption
            .encrypt(
                crate::encryption::Purpose::ReaderDictLicense,
                &secrecy::SecretString::from("rd_test".to_owned()),
            )
            .expect("encrypt token");
        sqlx::query!(
            "INSERT INTO reader_dict_license (origin, token, rejected) VALUES (?, ?, ?)",
            LICENSE_ORIGIN,
            token.as_slice(),
            0_i64,
        )
        .execute(database.pool())
        .await
        .expect("license row");
        for key in licensed {
            let purchase: Option<&str> = None;
            sqlx::query!(
                "INSERT INTO reader_dict_license_item (origin, dictionary, status, purchase) VALUES (?, ?, ?, ?)",
                LICENSE_ORIGIN,
                *key,
                "active",
                purchase
            )
            .execute(database.pool())
            .await
            .expect("license item");
        }
        service.with_license(license)
    };
    let (hub, events) = crate::view::hub_channel();
    let (rpc, session) = super::dictionaries::DictionariesRpc::for_test(
        service.clone(),
        dictionary_db.pool().clone(),
        dir.path().to_path_buf(),
        hub,
    );
    DictHarness {
        rpc: std::sync::Arc::new(rpc),
        session: Some(session),
        service,
        pool: dictionary_db.pool().clone(),
        dir,
        _database_dir: database_dir,
        events,
    }
}

fn hex_fingerprint(value: u8) -> String {
    format!("{value:064x}")
}

async fn seed_index_meta(
    pool: &sqlx::SqlitePool,
    path: &std::path::Path,
    fingerprint: &str,
    total: i64,
    indexed: Option<i64>,
    completed: bool,
) {
    let id = sqlx::query_scalar!(
        "INSERT INTO dictionary_index_meta (fingerprint, total_lines) VALUES (?, ?) RETURNING dict_id",
        fingerprint,
        total,
    )
    .fetch_one(pool)
    .await
    .expect("insert index meta");
    crate::dictionary::test_support::record_index_file(pool, path, Some(id)).await;
    if let Some(indexed) = indexed {
        sqlx::query!(
            "UPDATE dictionary_index_meta SET indexed_lines = ? WHERE dict_id = ?",
            indexed,
            id,
        )
        .execute(pool)
        .await
        .expect("update indexed lines");
    }
    if completed {
        sqlx::query!(
            "UPDATE dictionary_index_meta SET completed = 1 WHERE dict_id = ?",
            id,
        )
        .execute(pool)
        .await
        .expect("complete index");
    }
}

async fn wait_for_dictionaries(
    harness: &DictHarness,
    predicate: impl Fn(&public_proto::DictionariesOverview) -> bool,
) {
    let mut last = harness.rpc.overview().await.expect("overview");
    for _ in 0..3000 {
        last = harness.rpc.overview().await.expect("overview");
        if predicate(&last) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("dictionary state did not reach the expected condition: {last:?}");
}

fn install_for<'a>(
    overview: &'a public_proto::DictionariesOverview,
    id: &str,
) -> Option<&'a public_proto::DictionaryInstall> {
    overview.installs.iter().find(|install| install.id == id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn overview_shows_index_progress_and_a_failing_source() {
    let failed_url = spawn_dict_server(
        |_, _| DictReply {
            status: "404 Not Found",
            headers: Vec::new(),
            body: Vec::new(),
        },
        Duration::ZERO,
    )
    .await;
    let harness = dict_harness(Some(failed_url)).await;
    let fr = harness
        .service
        .seed_installed_for_test(
            crate::dictionary::SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await
        .expect("installed French");
    seed_index_meta(
        &harness.pool,
        &fr.join("seed.index"),
        &hex_fingerprint(1),
        100,
        Some(40),
        false,
    )
    .await;
    let fresh = harness
        .service
        .seed_installed_for_test(
            crate::dictionary::SourceId::ReaderDictMonolingual,
            "it",
            "2026-01-01",
            false,
        )
        .await
        .expect("fresh Italian");
    harness
        .service
        .seed_catalogue_for_test(&[reader_dict_entry("fr", "2026-04-01")])
        .await
        .expect("seed catalogue");

    let overview = harness.rpc.refresh(false).await.expect("refresh");
    assert_eq!(overview.sources.len(), 2);
    assert!(overview.sources.iter().any(|source| source.source
        == public_proto::DictionarySource::ReaderDictMonolingual
        && source.failed));

    let fr_id = "reader-dict-monolingual:fr".to_owned();
    let french = overview
        .installed
        .iter()
        .find(|entry| entry.id == fr_id)
        .expect("French installed");
    assert_eq!(french.label, "French");
    assert_eq!(french.from_language, "fr");
    assert_eq!(french.to_language, "fr");
    assert_eq!(french.available_version, "2026-04-01");
    assert!(french.update_available);
    let progress = french.indexing.as_option().expect("indexing French");
    assert_eq!(progress.indexed, 40);
    assert_eq!(progress.total, 100);

    let it_id = "reader-dict-monolingual:it".to_owned();
    let italian = overview
        .installed
        .iter()
        .find(|entry| entry.id == it_id)
        .expect("Italian installed");
    assert_eq!(italian.available_version, "");
    assert!(!italian.update_available);
    let fresh_progress = italian.indexing.as_option().expect("indexing new Italian");
    assert_eq!(fresh_progress.indexed, 0);
    assert_eq!(fresh_progress.total, 0);

    seed_index_meta(
        &harness.pool,
        &fresh.join("seed.index"),
        &hex_fingerprint(2),
        100,
        None,
        true,
    )
    .await;
    let overview = harness.rpc.overview().await.expect("overview");
    let italian = overview
        .installed
        .iter()
        .find(|entry| entry.id == it_id)
        .expect("Italian installed");
    assert!(
        italian.indexing.as_option().is_none(),
        "a finished index has no progress"
    );

    tokio::fs::write(fresh.join("seed.index"), b"replaced index")
        .await
        .expect("replace index");
    let overview = harness.rpc.overview().await.expect("overview");
    let italian = overview
        .installed
        .iter()
        .find(|entry| entry.id == it_id)
        .expect("Italian installed");
    let stale_progress = italian.indexing.as_option().expect("stale index waits");
    assert_eq!(stale_progress.indexed, 0);
    assert_eq!(stale_progress.total, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_available_uses_the_stored_catalogue_without_a_request() {
    let requests = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let for_server = std::sync::Arc::clone(&requests);
    let url = spawn_dict_server(
        move |_, _| {
            for_server.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            DictReply::ok(Vec::new())
        },
        Duration::ZERO,
    )
    .await;
    let harness = dict_harness(Some(url.clone())).await;
    harness
        .service
        .seed_catalogue_for_test(&[
            reader_dict_entry("fr", "2026-04-01"),
            reader_dict_entry("it", "2026-04-01"),
        ])
        .await
        .expect("seed catalogue");
    requests.store(0, std::sync::atomic::Ordering::SeqCst);

    let available = harness.rpc.list_available().await.expect("list available");
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(available.dictionaries.len(), 2);
    let french = available
        .dictionaries
        .iter()
        .find(|entry| entry.id == "reader-dict-monolingual:fr")
        .expect("French offered");
    assert_eq!(french.website, "https://www.reader-dict.com/get/fr/fr");
    assert_eq!(french.licence, "CC BY-SA 4.0");
    assert!(french.offers_etymologies);
    assert_eq!(french.from_language, "fr");
    assert_eq!(french.version, "2026-04-01");
    assert_eq!(french.kind, public_proto::DictionaryKind::Monolingual);
    assert!(french.price.as_option().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_available_shows_paid_kinds_languages_and_prices() {
    let harness = dict_harness(None).await;
    let bilingual = crate::dictionary::CatalogueEntry {
        source: crate::dictionary::SourceId::ReaderDictPaid,
        key: "es-fr".to_owned(),
        from_lang: "es".to_owned(),
        to_lang: "fr".to_owned(),
        ..reader_dict_entry("es-fr", "2026-04-01")
    };
    let universal = crate::dictionary::CatalogueEntry {
        source: crate::dictionary::SourceId::ReaderDictPaid,
        key: "all-fr".to_owned(),
        from_lang: "all".to_owned(),
        to_lang: "fr".to_owned(),
        ..reader_dict_entry("all-fr", "2026-04-01")
    };
    harness
        .service
        .seed_catalogue_for_test(&[bilingual, universal])
        .await
        .expect("seed catalogue");

    let available = harness.rpc.list_available().await.expect("list available");
    let bilingual_entry = available
        .dictionaries
        .iter()
        .find(|entry| entry.id == "reader-dict-paid:es-fr")
        .expect("Bilingual offered");
    assert_eq!(
        bilingual_entry.source,
        public_proto::DictionarySource::ReaderDictPaid
    );
    assert_eq!(
        bilingual_entry.kind,
        public_proto::DictionaryKind::Bilingual
    );
    assert_eq!(bilingual_entry.from_language, "es");
    assert_eq!(bilingual_entry.to_language, "fr");
    assert_eq!(
        bilingual_entry.website,
        "https://www.reader-dict.com/get/es/fr"
    );
    assert!(bilingual_entry.price.as_option().is_none());
    let universal_entry = available
        .dictionaries
        .iter()
        .find(|entry| entry.id == "reader-dict-paid:all-fr")
        .expect("Universal offered");
    assert_eq!(
        universal_entry.kind,
        public_proto::DictionaryKind::Universal
    );
    assert_eq!(universal_entry.from_language, "");
    assert_eq!(universal_entry.to_language, "fr");
    assert_eq!(
        universal_entry.website,
        "https://www.reader-dict.com/get/all/fr"
    );
    assert!(universal_entry.price.as_option().is_none());

    harness
        .service
        .seed_prices_for_test(&[
            (
                crate::dictionary::DictionaryKind::Bilingual,
                crate::dictionary::Price {
                    cents: 499,
                    currency: "EUR".to_owned(),
                },
            ),
            (
                crate::dictionary::DictionaryKind::Universal,
                crate::dictionary::Price {
                    cents: 1999,
                    currency: "EUR".to_owned(),
                },
            ),
        ])
        .await
        .expect("seed prices");

    let available = harness.rpc.list_available().await.expect("list available");
    let bilingual_entry = available
        .dictionaries
        .iter()
        .find(|entry| entry.id == "reader-dict-paid:es-fr")
        .expect("Bilingual offered");
    let price = bilingual_entry.price.as_option().expect("Bilingual price");
    assert_eq!(price.cents, 499);
    assert_eq!(price.currency, "EUR");
    let universal_entry = available
        .dictionaries
        .iter()
        .find(|entry| entry.id == "reader-dict-paid:all-fr")
        .expect("Universal offered");
    let price = universal_entry.price.as_option().expect("Universal price");
    assert_eq!(price.cents, 1999);
    assert_eq!(price.currency, "EUR");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn overview_shows_the_installed_and_the_offered_file_date() {
    let archive = zip_dict_bytes(&[
        ("dictorg-fr-fr.index", b"index"),
        ("dictorg-fr-fr.dict", b"dict"),
    ]);
    let url = spawn_dict_server(
        move |method, request| {
            if request.starts_with("GET /api/v1/dictionaries ") {
                return DictReply::ok(
                    br#"{"fr":{"fr":{"formats":"dictorg","updated":"2026-04-01","words":10,"name":"French"}}}"#
                        .to_vec(),
                );
            }
            if request.starts_with("GET /api/v1/prices ") {
                return DictReply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
            }
            if request.to_ascii_lowercase().contains("if-modified-since:") {
                return DictReply {
                    status: "200 OK",
                    headers: vec![(
                        "Last-Modified".to_owned(),
                        "Sun, 01 Nov 2026 00:00:00 GMT".to_owned(),
                    )],
                    body: Vec::new(),
                };
            }
            let mut reply = ranged_dict_reply(archive.clone(), method, request);
            reply.headers.push((
                "Last-Modified".to_owned(),
                "Thu, 01 Oct 2026 00:00:00 GMT".to_owned(),
            ));
            reply
        },
        Duration::ZERO,
    )
    .await;
    let harness = dict_harness(Some(url)).await;
    harness
        .service
        .seed_catalogue_for_test(&[reader_dict_entry("fr", "2026-04-01")])
        .await
        .expect("seed catalogue");
    let id = "reader-dict-monolingual:fr";
    harness.rpc.install(id, false).await.expect("install");
    wait_for_dictionaries(&harness, |overview| {
        install_for(overview, id).is_none() && !overview.installed.is_empty()
    })
    .await;

    let installed = harness.rpc.overview().await.expect("overview").installed;
    assert_eq!(
        installed[0].file_date.as_option().map(|date| date.seconds),
        Some(1_790_812_800)
    );
    assert!(installed[0].available_file_date.as_option().is_none());

    let installed = harness.rpc.refresh(false).await.expect("refresh").installed;
    assert!(installed[0].update_available);
    assert_eq!(
        installed[0]
            .available_file_date
            .as_option()
            .map(|date| date.seconds),
        Some(1_793_491_200)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_only_if_due_skips_recently_checked_sources() {
    let gets = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let url = spawn_dict_server(
        catalogue_handler(std::sync::Arc::clone(&gets)),
        Duration::ZERO,
    )
    .await;
    let harness = dict_harness(Some(url)).await;

    harness.rpc.refresh(false).await.expect("forced refresh");
    let checked = gets.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(checked, 2);

    harness.rpc.refresh(true).await.expect("due refresh");
    assert_eq!(gets.load(std::sync::atomic::Ordering::SeqCst), checked);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forced_refresh_during_a_due_check_runs_a_second_check() {
    let gets = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let url = spawn_dict_server(
        catalogue_handler(std::sync::Arc::clone(&gets)),
        Duration::from_millis(150),
    )
    .await;
    let harness = dict_harness(Some(url)).await;

    let due = tokio::spawn({
        let rpc = std::sync::Arc::clone(&harness.rpc);
        async move { rpc.refresh(true).await }
    });
    wait_for_catalogue_gets(&gets, 1).await;
    let forced = tokio::spawn({
        let rpc = std::sync::Arc::clone(&harness.rpc);
        async move { rpc.refresh(false).await }
    });
    due.await.expect("due task").expect("due refresh");
    forced.await.expect("forced task").expect("forced refresh");
    assert_eq!(gets.load(std::sync::atomic::Ordering::SeqCst), 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_forced_refreshes_share_one_check() {
    let gets = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let url = spawn_dict_server(
        catalogue_handler(std::sync::Arc::clone(&gets)),
        Duration::from_millis(150),
    )
    .await;
    let harness = dict_harness(Some(url)).await;

    let first = tokio::spawn({
        let rpc = std::sync::Arc::clone(&harness.rpc);
        async move { rpc.refresh(false).await }
    });
    wait_for_catalogue_gets(&gets, 1).await;
    let second = tokio::spawn({
        let rpc = std::sync::Arc::clone(&harness.rpc);
        async move { rpc.refresh(false).await }
    });
    first.await.expect("first task").expect("first refresh");
    second.await.expect("second task").expect("second refresh");
    assert_eq!(gets.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interrupted_refresh_runs_another_check() {
    let gets = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let url = spawn_dict_server(
        catalogue_handler(std::sync::Arc::clone(&gets)),
        Duration::from_millis(300),
    )
    .await;
    let harness = dict_harness(Some(url)).await;

    let mut first = Box::pin(harness.rpc.refresh(false));
    tokio::select! {
        biased;
        _ = first.as_mut() => panic!("the first check finished before it was interrupted"),
        () = wait_for_catalogue_gets(&gets, 1) => {}
    }
    let mut second = Box::pin(harness.rpc.refresh(false));
    tokio::select! {
        biased;
        _ = second.as_mut() => panic!("the second call did not wait for the first"),
        () = std::future::ready(()) => {}
    }
    drop(first);

    let overview = second.await.expect("second refresh");
    assert!(!overview.sources.is_empty());
    assert!(overview.sources.iter().all(|source| !source.failed));
    assert!(
        gets.load(std::sync::atomic::Ordering::SeqCst) >= 3,
        "the second call checks both sources itself"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_of_an_included_paid_dictionary_is_queued() {
    let archive = zip_dict_bytes(&[
        ("dictorg-es-fr.index", b"index"),
        ("dictorg-es-fr.dict", b"dict"),
    ]);
    let url = spawn_dict_server(
        {
            let archive = archive.clone();
            move |method, request| ranged_dict_reply(archive.clone(), method, request)
        },
        Duration::from_millis(200),
    )
    .await;
    let harness = dict_harness_with_license(Some(url), &["es-fr"]).await;
    harness
        .service
        .seed_catalogue_for_test(&[crate::dictionary::CatalogueEntry {
            source: crate::dictionary::SourceId::ReaderDictPaid,
            key: "es-fr".to_owned(),
            from_lang: "es".to_owned(),
            to_lang: "fr".to_owned(),
            ..reader_dict_entry("es-fr", "2026-04-01")
        }])
        .await
        .expect("seed catalogue");
    let overview = harness
        .rpc
        .install("reader-dict-paid:es-fr", false)
        .await
        .expect("included paid install");
    assert!(
        overview
            .installs
            .iter()
            .any(|install| install.id == "reader-dict-paid:es-fr")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_of_a_paid_dictionary_is_refused_before_queueing() {
    let harness = dict_harness(None).await;
    harness
        .service
        .seed_catalogue_for_test(&[crate::dictionary::CatalogueEntry {
            source: crate::dictionary::SourceId::ReaderDictPaid,
            key: "es-fr".to_owned(),
            from_lang: "es".to_owned(),
            to_lang: "fr".to_owned(),
            ..reader_dict_entry("es-fr", "2026-04-01")
        }])
        .await
        .expect("seed catalogue");
    let error = harness
        .rpc
        .install("reader-dict-paid:es-fr", false)
        .await
        .expect_err("paid install");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
    assert_eq!(
        error.message.as_deref(),
        Some("dictionary cannot be installed with this license")
    );
    assert!(
        harness
            .rpc
            .overview()
            .await
            .expect("overview")
            .installs
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_options_report_both_reader_sizes() {
    let archive = zip_dict_bytes(&[
        ("dictorg-fr-fr.index", b"index"),
        ("dictorg-fr-fr.dict", b"dict"),
    ]);
    let url = spawn_dict_server(
        {
            let archive = archive.clone();
            move |method, request| ranged_dict_reply(archive.clone(), method, request)
        },
        Duration::ZERO,
    )
    .await;
    let harness = dict_harness(Some(url)).await;
    harness
        .service
        .seed_catalogue_for_test(&[reader_dict_entry("fr", "2026-04-01")])
        .await
        .expect("seed catalogue");

    let options = harness
        .rpc
        .install_options("reader-dict-monolingual:fr")
        .await
        .expect("options");
    assert_eq!(options.options.len(), 2);
    assert!(!options.options[0].etymologies);
    assert!(options.options[1].etymologies);
    assert_eq!(options.options[0].download_bytes, archive.len() as u64);
    assert_eq!(options.options[1].download_bytes, archive.len() as u64);
    let error = harness
        .rpc
        .install_options("reader-dict-monolingual:missing")
        .await
        .expect_err("unknown id");
    assert_eq!(error.code, connectrpc::ErrorCode::NotFound);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_installs_run_in_order_and_a_duplicate_is_ignored() {
    let archive = zip_dict_bytes(&[
        ("dictorg-fr-fr.index", b"index"),
        ("dictorg-fr-fr.dict", b"dict"),
    ]);
    let url = spawn_dict_server(
        {
            let archive = archive.clone();
            move |method, request| ranged_dict_reply(archive.clone(), method, request)
        },
        Duration::from_millis(80),
    )
    .await;
    let harness = dict_harness(Some(url)).await;
    harness
        .service
        .seed_catalogue_for_test(&[
            reader_dict_entry("fr", "2026-04-01"),
            crate::dictionary::CatalogueEntry {
                key: "it".to_owned(),
                from_lang: "it".to_owned(),
                to_lang: "it".to_owned(),
                ..reader_dict_entry("it", "2026-04-01")
            },
        ])
        .await
        .expect("seed catalogue");
    let fr_id = "reader-dict-monolingual:fr".to_owned();
    let it_id = "reader-dict-monolingual:it".to_owned();

    harness
        .rpc
        .install(&fr_id, false)
        .await
        .expect("install fr");
    wait_for_dictionaries(&harness, |overview| {
        install_for(overview, &fr_id)
            .is_some_and(|install| install.phase == public_proto::InstallPhase::Downloading)
    })
    .await;
    harness
        .rpc
        .install(&it_id, false)
        .await
        .expect("install it");
    let overview = harness.rpc.overview().await.expect("overview");
    let ids: Vec<_> = overview
        .installs
        .iter()
        .map(|install| install.id.as_str())
        .collect();
    assert_eq!(ids, vec![fr_id.as_str(), it_id.as_str()]);
    assert_eq!(
        overview.installs[1].phase,
        public_proto::InstallPhase::Queued
    );

    harness.rpc.install(&fr_id, false).await.expect("duplicate");
    assert_eq!(
        harness
            .rpc
            .overview()
            .await
            .expect("overview")
            .installs
            .len(),
        2
    );
    wait_for_dictionaries(&harness, |overview| overview.installs.is_empty()).await;
    let overview = harness.rpc.overview().await.expect("overview");
    assert!(overview.installed.iter().any(|entry| entry.id == fr_id));
    assert!(overview.installed.iter().any(|entry| entry.id == it_id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_removes_a_queued_or_downloading_install() {
    let archive = zip_dict_bytes(&[
        ("dictorg-fr-fr.index", b"index"),
        ("dictorg-fr-fr.dict", b"dict"),
    ]);
    let url = spawn_dict_server(
        {
            let archive = archive.clone();
            move |method, request| ranged_dict_reply(archive.clone(), method, request)
        },
        Duration::from_millis(200),
    )
    .await;
    let harness = dict_harness(Some(url)).await;
    harness
        .service
        .seed_catalogue_for_test(&[
            reader_dict_entry("fr", "2026-04-01"),
            crate::dictionary::CatalogueEntry {
                key: "it".to_owned(),
                from_lang: "it".to_owned(),
                to_lang: "it".to_owned(),
                ..reader_dict_entry("it", "2026-04-01")
            },
        ])
        .await
        .expect("seed catalogue");
    let fr_id = "reader-dict-monolingual:fr".to_owned();
    let it_id = "reader-dict-monolingual:it".to_owned();

    harness
        .rpc
        .install(&fr_id, false)
        .await
        .expect("install fr");
    wait_for_dictionaries(&harness, |overview| {
        install_for(overview, &fr_id)
            .is_some_and(|install| install.phase == public_proto::InstallPhase::Downloading)
    })
    .await;
    harness
        .rpc
        .install(&it_id, false)
        .await
        .expect("install it");
    let overview = harness.rpc.cancel(&it_id).await.expect("cancel queued");
    assert!(overview.installs.iter().all(|install| install.id != it_id));

    let overview = harness.rpc.cancel(&fr_id).await.expect("cancel running");
    assert!(overview.installs.is_empty());
    wait_for_dictionaries(&harness, |overview| overview.installs.is_empty()).await;
    assert!(!harness.dir.path().join("reader-dict/.fr.partial").exists());
    assert!(!harness.dir.path().join("reader-dict/.it.partial").exists());
    assert!(
        harness
            .rpc
            .overview()
            .await
            .expect("overview")
            .installed
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_install_stays_listed_until_a_new_install_retries_it() {
    let archive = zip_dict_bytes(&[
        ("dictorg-fr-fr.index", b"index"),
        ("dictorg-fr-fr.dict", b"dict"),
    ]);
    let attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fail = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let for_server = std::sync::Arc::clone(&attempts);
    let fail_for_server = std::sync::Arc::clone(&fail);
    let url = spawn_dict_server(
        {
            let archive = archive.clone();
            move |method, request| {
                if method == "HEAD" {
                    return ranged_dict_reply(archive.clone(), method, request);
                }
                for_server.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if fail_for_server.load(std::sync::atomic::Ordering::SeqCst) {
                    return DictReply {
                        status: "404 Not Found",
                        headers: Vec::new(),
                        body: Vec::new(),
                    };
                }
                ranged_dict_reply(archive.clone(), method, request)
            }
        },
        Duration::ZERO,
    )
    .await;
    let harness = dict_harness(Some(url)).await;
    harness
        .service
        .seed_catalogue_for_test(&[reader_dict_entry("fr", "2026-04-01")])
        .await
        .expect("seed catalogue");
    let id = "reader-dict-monolingual:fr".to_owned();

    harness.rpc.install(&id, false).await.expect("install");
    wait_for_dictionaries(&harness, |overview| {
        install_for(overview, &id)
            .is_some_and(|install| install.phase == public_proto::InstallPhase::Failed)
    })
    .await;
    let overview = harness.rpc.overview().await.expect("overview");
    assert_eq!(
        install_for(&overview, &id).expect("failed install").failure,
        public_proto::InstallFailure::Download
    );
    assert!(
        harness
            .rpc
            .overview()
            .await
            .expect("overview")
            .installed
            .is_empty()
    );
    fail.store(false, std::sync::atomic::Ordering::SeqCst);

    harness.rpc.install(&id, false).await.expect("retry");
    wait_for_dictionaries(&harness, |overview| {
        overview.installs.is_empty() && overview.installed.iter().any(|entry| entry.id == id)
    })
    .await;
    assert!(attempts.load(std::sync::atomic::Ordering::SeqCst) > 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_the_session_during_a_download_keeps_the_old_version() {
    let archive = zip_dict_bytes(&[
        ("dictorg-fr-fr.index", b"new-index"),
        ("dictorg-fr-fr.dict", b"new-dict"),
    ]);
    let url = spawn_dict_server(
        {
            let archive = archive.clone();
            move |method, request| ranged_dict_reply(archive.clone(), method, request)
        },
        Duration::from_millis(300),
    )
    .await;
    let mut harness = dict_harness(Some(url)).await;
    harness
        .service
        .seed_catalogue_for_test(&[reader_dict_entry("fr", "2026-04-01")])
        .await
        .expect("seed catalogue");
    let dest = harness
        .service
        .seed_installed_for_test(
            crate::dictionary::SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await
        .expect("installed French");
    let id = "reader-dict-monolingual:fr".to_owned();
    let held_by_request = std::sync::Arc::clone(&harness.rpc);
    harness.rpc.install(&id, false).await.expect("install");
    wait_for_dictionaries(&harness, |overview| {
        install_for(overview, &id)
            .is_some_and(|install| install.phase == public_proto::InstallPhase::Downloading)
    })
    .await;

    harness.session.take();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        harness
            .rpc
            .overview()
            .await
            .expect("overview")
            .installs
            .is_empty()
    );
    let overview = harness.rpc.overview().await.expect("overview");
    let french = overview
        .installed
        .iter()
        .find(|entry| entry.id == id)
        .expect("old French still installed");
    assert_eq!(french.version, "2026-01-01");
    assert_eq!(
        std::fs::read(dest.join("seed.index")).expect("old index"),
        b"index"
    );
    assert!(!harness.dir.path().join("reader-dict/.fr.partial").exists());
    assert!(!dest.join("Reader-Dict-fr.index").exists());
    drop(held_by_request);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_rejects_crafted_or_busy_ids_and_keeps_neighbour_files() {
    let mut harness = dict_harness(None).await;
    let folder = harness.dir.path().join("mydicts");
    std::fs::create_dir_all(&folder).expect("manual folder");
    for name in ["spanish", "other"] {
        std::fs::write(folder.join(format!("{name}.index")), b"index").expect("manual index");
        std::fs::write(folder.join(format!("{name}.dict")), b"dict").expect("manual dict");
    }
    std::fs::write(folder.join("notes.txt"), b"keep").expect("note");

    let crafted = harness
        .rpc
        .delete("manual:../mydicts/spanish")
        .await
        .expect_err("crafted manual id");
    assert_eq!(crafted.code, connectrpc::ErrorCode::NotFound);
    let unknown = harness
        .rpc
        .delete("reader-dict-monolingual:fr")
        .await
        .expect_err("unregistered id");
    assert_eq!(unknown.code, connectrpc::ErrorCode::NotFound);
    assert!(folder.join("spanish.index").exists());

    harness
        .rpc
        .delete("manual:mydicts/spanish")
        .await
        .expect("delete manual dictionary");
    assert!(!folder.join("spanish.index").exists());
    assert!(!folder.join("spanish.dict").exists());
    assert!(folder.join("other.index").exists());
    assert!(folder.join("notes.txt").exists());
    assert!(folder.exists());
    let events: Vec<_> = harness.events.try_iter().collect();
    assert!(
        events
            .iter()
            .any(|message| matches!(message.event, Event::ReindexDictionaries))
    );
    assert!(
        events
            .iter()
            .any(|message| matches!(message.event, Event::ReloadDictionaries))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropped_delete_request_still_finishes() {
    let mut harness = dict_harness(None).await;
    let dest = harness
        .service
        .seed_installed_for_test(
            crate::dictionary::SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await
        .expect("installed French");
    let id = "reader-dict-monolingual:fr";

    let mut request = Box::pin(harness.rpc.delete(id));
    tokio::select! {
        biased;
        result = request.as_mut() => panic!("delete finished before it could be dropped: {result:?}"),
        () = std::future::ready(()) => {}
    }
    drop(request);

    let mut reindexed = false;
    let mut reloaded = false;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !(reindexed && reloaded) {
            let message = harness.events.recv().await.expect("hub event");
            match message.event {
                Event::ReindexDictionaries => reindexed = true,
                Event::ReloadDictionaries => reloaded = true,
                _ => {}
            }
        }
    })
    .await
    .expect("delete events");

    assert!(!dest.exists());
    let installed = harness.service.list_installed().await.expect("installed");
    assert!(installed.iter().all(|entry| entry.id.to_string() != id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_while_installing_is_refused() {
    let archive = zip_dict_bytes(&[
        ("dictorg-fr-fr.index", b"index"),
        ("dictorg-fr-fr.dict", b"dict"),
    ]);
    let url = spawn_dict_server(
        {
            let archive = archive.clone();
            move |method, request| ranged_dict_reply(archive.clone(), method, request)
        },
        Duration::from_millis(200),
    )
    .await;
    let harness = dict_harness(Some(url)).await;
    harness
        .service
        .seed_catalogue_for_test(&[reader_dict_entry("fr", "2026-04-01")])
        .await
        .expect("seed catalogue");
    let id = "reader-dict-monolingual:fr".to_owned();
    harness.rpc.install(&id, false).await.expect("install");
    let error = harness.rpc.delete(&id).await.expect_err("busy delete");
    assert_eq!(error.code, connectrpc::ErrorCode::FailedPrecondition);
}
