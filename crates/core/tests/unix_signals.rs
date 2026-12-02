//! Signal delivery tests.
//!
//! These live in an integration test so the unit-test binary keeps the
//! default signal dispositions: a Tokio signal handler stays installed for the
//! lifetime of the process, and the unit-test binary would otherwise stop
//! responding to Ctrl-C.

use std::time::Duration;

use cadmus_core::unix_signals::UnixSignals;
use cadmus_core::view::{EntryId, Event, Hub, HubReceiver};
use tokio::signal::unix::{Signal, SignalKind, signal};

/// Serializes the tests that signal the whole process.
static SIGNAL_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How long a test waits for an event that must arrive.
const EVENT_TIMEOUT: Duration = Duration::from_secs(5);

fn test_hub() -> (Hub, HubReceiver) {
    tokio::sync::mpsc::unbounded_channel()
}

/// Sends a signal to this process after [`UnixSignals::install`] has registered handlers.
///
/// # Safety
///
/// `install()` has replaced the default disposition for this signal.
fn send(sig: i32) {
    unsafe { libc::kill(libc::getpid(), sig) };
}

/// Registers a second listener for `kind` so a test can observe signal delivery
/// independently of [`UnixSignals`].
fn probe(kind: SignalKind) -> Signal {
    signal(kind).expect("failed to register a signal probe")
}

/// Asserts `sig` no longer uses its default disposition.
///
/// A probe keeps the process alive for the signal it listens to, so without
/// this check a regression that stops [`UnixSignals`] handling `sig` would be
/// masked by the probe's handler.
fn assert_handler_installed(sig: i32) {
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::sigaction(sig, std::ptr::null(), &mut action) };
    assert_eq!(result, 0, "failed to query the handler for signal {sig}");
    assert_ne!(
        action.sa_sigaction,
        libc::SIG_DFL,
        "UnixSignals must install a handler for signal {sig} before any probe listens"
    );
    assert_ne!(
        action.sa_sigaction,
        libc::SIG_IGN,
        "signal {sig} must be handled, not merely ignored"
    );
}

/// Sends `sig` and waits until the process delivered it and the listener ran.
///
/// The probe proves the kernel delivered the signal and the yield lets the
/// listener — woken by the same delivery — take its turn, so a negative check
/// that follows is not a wall-clock window. The yield only hands the listener
/// its turn on the default current-thread runtime that `#[tokio::test]`
/// builds; on a multi-thread runtime the barrier would be weaker but never
/// flaky.
async fn send_and_settle(sig: i32, probe: &mut Signal) {
    send(sig);
    tokio::time::timeout(EVENT_TIMEOUT, probe.recv())
        .await
        .expect("the signal was not delivered to the process")
        .expect("the probe stream was closed");
    tokio::task::yield_now().await;
}

async fn next_event(rx: &mut HubReceiver) -> Event {
    tokio::time::timeout(EVENT_TIMEOUT, rx.recv())
        .await
        .expect("the signal did not reach the hub")
        .expect("the hub is closed")
        .event
}

#[tokio::test]
async fn sigusr1_reaches_the_hub_as_restart() {
    let _guard = SIGNAL_TEST_LOCK.lock().await;
    let mut signals = UnixSignals::install();
    let (tx, mut rx) = test_hub();
    signals.attach(tx);

    send(libc::SIGUSR1);

    let event = next_event(&mut rx).await;
    assert!(
        matches!(event, Event::Select(EntryId::Restart)),
        "expected a restart request, got {event:?}"
    );
}

#[tokio::test]
async fn sigterm_reaches_the_hub_as_quit() {
    let _guard = SIGNAL_TEST_LOCK.lock().await;
    let mut signals = UnixSignals::install();
    let (tx, mut rx) = test_hub();
    signals.attach(tx);

    send(libc::SIGTERM);

    let event = next_event(&mut rx).await;
    assert!(
        matches!(event, Event::Select(EntryId::Quit)),
        "expected a quit request, got {event:?}"
    );
}

#[tokio::test]
async fn sigint_reaches_the_hub_as_quit() {
    let _guard = SIGNAL_TEST_LOCK.lock().await;
    let mut signals = UnixSignals::install();
    let (tx, mut rx) = test_hub();
    signals.attach(tx);

    send(libc::SIGINT);

    let event = next_event(&mut rx).await;
    assert!(
        matches!(event, Event::Select(EntryId::Quit)),
        "expected a quit request, got {event:?}"
    );
}

#[tokio::test]
async fn a_later_usr1_is_ignored_after_term() {
    let _guard = SIGNAL_TEST_LOCK.lock().await;
    let mut signals = UnixSignals::install();
    let (tx, mut rx) = test_hub();
    signals.attach(tx);
    let mut usr1_probe = probe(SignalKind::user_defined1());

    send(libc::SIGTERM);
    let event = next_event(&mut rx).await;
    assert!(
        matches!(event, Event::Select(EntryId::Quit)),
        "expected a quit request, got {event:?}"
    );

    send_and_settle(libc::SIGUSR1, &mut usr1_probe).await;

    assert!(
        rx.try_recv().is_err(),
        "a SIGUSR1 after SIGTERM must not post another event"
    );
}

#[tokio::test]
async fn a_refused_exit_allows_another_request() {
    let _guard = SIGNAL_TEST_LOCK.lock().await;
    let mut signals = UnixSignals::install();
    let (tx, mut rx) = test_hub();
    signals.attach(tx);

    send(libc::SIGTERM);
    let event = next_event(&mut rx).await;
    assert!(
        matches!(event, Event::Select(EntryId::Quit)),
        "expected a quit request, got {event:?}"
    );

    signals.reset();

    send(libc::SIGTERM);
    let event = next_event(&mut rx).await;
    assert!(
        matches!(event, Event::Select(EntryId::Quit)),
        "expected a second quit request after reset, got {event:?}"
    );
}

#[tokio::test]
async fn a_term_before_attach_still_reaches_the_hub() {
    let _guard = SIGNAL_TEST_LOCK.lock().await;
    let mut signals = UnixSignals::install();
    let mut term_probe = probe(SignalKind::terminate());
    send_and_settle(libc::SIGTERM, &mut term_probe).await;
    let (tx, mut rx) = test_hub();
    signals.attach(tx);

    let event = next_event(&mut rx).await;
    assert!(
        matches!(event, Event::Select(EntryId::Quit)),
        "a buffered SIGTERM should post a quit request, got {event:?}"
    );
}

#[tokio::test]
async fn hangup_is_ignored_and_term_still_quits_once() {
    let _guard = SIGNAL_TEST_LOCK.lock().await;
    let mut signals = UnixSignals::install();
    let (tx, mut rx) = test_hub();
    signals.attach(tx);
    assert_handler_installed(libc::SIGHUP);
    let mut hangup_probe = probe(SignalKind::hangup());

    send_and_settle(libc::SIGHUP, &mut hangup_probe).await;

    send(libc::SIGTERM);
    let event = next_event(&mut rx).await;
    assert!(
        matches!(event, Event::Select(EntryId::Quit)),
        "expected a quit request, got {event:?}"
    );

    send_and_settle(libc::SIGHUP, &mut hangup_probe).await;

    assert!(
        rx.try_recv().is_err(),
        "SIGTERM must quit exactly once; an extra event followed Quit"
    );
}

#[tokio::test]
async fn stop_completes() {
    let _guard = SIGNAL_TEST_LOCK.lock().await;
    let mut signals = UnixSignals::install();
    let (tx, mut rx) = test_hub();
    signals.attach(tx);
    let mut term_probe = probe(SignalKind::terminate());

    signals.stop().await;
    assert!(
        matches!(
            rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        ),
        "stop() must join the listener and drop its hub sender"
    );
    send_and_settle(libc::SIGTERM, &mut term_probe).await;

    assert!(
        rx.try_recv().is_err(),
        "a stopped listener must not post events"
    );
}
