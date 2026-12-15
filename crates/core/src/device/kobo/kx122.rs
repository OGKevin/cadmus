//! kx122 accelerometer interrupt latch recovery.
//!
//! The vendor driver skips the first interrupt after resume without reading
//! `INT_REL`. When that interrupt carries a tilt source, the active-low INT1 pin
//! stays asserted on an edge-triggered line and rotation stops. This watchdog
//! reads the latch and releases it only after confirming the driver is not
//! handling the event.

use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::device::linux::interrupts::read_irq_count;
use crate::device::linux::sys;
use crate::logging::LogOnChange;
use crate::task::{BackgroundTask, TaskId, sleep_unless_cancelled};
use crate::view::Hub;

const SYSFS_ROOT: &str = "/sys/bus/i2c/devices";
const DEVICE_NAME: &str = "kx122";
const IRQ: u32 = 45;
const POLL_INTERVAL: Duration = Duration::from_millis(500);
const CONFIRM_DELAY: Duration = Duration::from_millis(150);

/// Register addresses and status bits generated from FBInk's
/// `kx122-kobo.h` by the `kx122` unit of the build-deps bindings.
mod kx122_sys {
    #![allow(
        non_upper_case_globals,
        non_camel_case_types,
        non_snake_case,
        dead_code
    )]

    include!(concat!(env!("OUT_DIR"), "/kx122.rs"));
}

use kx122_sys::{
    KX122_INS2, KX122_INS2_TPS, KX122_INT_REL, KX122_STATUS_REG, KX122_STATUS_REG_INT,
};

/// Bus and address of a discovered kx122.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kx122Address {
    bus: u8,
    address: u16,
}

impl Kx122Address {
    fn device_path(self) -> PathBuf {
        PathBuf::from(format!("/dev/i2c-{}", self.bus))
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Kx122Error {
    #[error("failed to read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to open {path}: {source}")]
    Open {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid kx122 device directory name `{0}`")]
    InvalidDeviceName(String),
    #[error("failed to select I2C address {address:#04x}: {source}")]
    SelectAddress {
        address: u16,
        #[source]
        source: std::io::Error,
    },
    #[error("I2C register {register:#04x} read failed: {source}")]
    Ioctl {
        register: u8,
        #[source]
        source: std::io::Error,
    },
    #[error("IRQ {0} is missing from /proc/interrupts")]
    MissingIrq(u32),
    #[error("blocking I2C worker failed: {0}")]
    Join(#[from] tokio::task::JoinError),
}

/// Finds the kx122 under the i2c device tree.
///
/// A missing tree means there is no sensor to recover; a tree that exists but
/// contains no kx122 is also a no-op. A kx122 entry with an unparseable
/// `bus-address` name is an error because the watchdog cannot address it.
pub(crate) async fn discover(root: &Path) -> Result<Option<Kx122Address>, Kx122Error> {
    let mut entries = match tokio::fs::read_dir(root).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(Kx122Error::Read {
                path: root.to_path_buf(),
                source,
            });
        }
    };

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|source| Kx122Error::Read {
            path: root.to_path_buf(),
            source,
        })?
    {
        let name_path = entry.path().join("name");
        let name = match tokio::fs::read_to_string(&name_path).await {
            Ok(name) => name,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(Kx122Error::Read {
                    path: name_path,
                    source,
                });
            }
        };
        if name.trim() != DEVICE_NAME {
            continue;
        }

        let dir_name = entry.file_name();
        let dir_name = dir_name.to_str().ok_or_else(|| {
            Kx122Error::InvalidDeviceName(dir_name.to_string_lossy().into_owned())
        })?;
        return parse_device_name(dir_name)
            .map(Some)
            .ok_or_else(|| Kx122Error::InvalidDeviceName(dir_name.to_owned()));
    }

    Ok(None)
}

fn parse_device_name(name: &str) -> Option<Kx122Address> {
    let (bus, address) = name.split_once('-')?;
    let bus = bus.parse::<u8>().ok()?;
    let address = u16::from_str_radix(address, 16).ok()?;
    (address <= 0x7f).then_some(Kx122Address { bus, address })
}

/// A kx122 opened for raw SMBus byte reads.
struct I2cKx122 {
    file: Arc<std::fs::File>,
}

impl I2cKx122 {
    async fn open(address: Kx122Address) -> Result<Self, Kx122Error> {
        let path = address.device_path();
        let file = tokio::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .await
            .map_err(|source| Kx122Error::Open {
                path: path.clone(),
                source,
            })?;
        let file = Arc::new(file.into_std().await);
        let file_for_ioctl = Arc::clone(&file);
        crate::runtime::spawn_blocking(move || {
            select_slave_address(&file_for_ioctl, address.address)
        })
        .await??;
        Ok(Self { file })
    }

    async fn read_register(&self, register: u8) -> Result<u8, Kx122Error> {
        let file = Arc::clone(&self.file);
        crate::runtime::spawn_blocking(move || read_smbus_byte(&file, register)).await?
    }
}

/// Selects the kx122 address on an open i2c character device.
///
/// The `ioctl` is unsafe because it passes a raw file descriptor and a request
/// code to the kernel. The descriptor comes from an open `/dev/i2c-N` file that
/// stays alive through the `Arc` held by the blocking worker, and
/// `sys::I2C_SLAVE_FORCE` takes the 7-bit address as an unsigned long.
fn select_slave_address(file: &std::fs::File, address: u16) -> Result<(), Kx122Error> {
    let result = unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            sys::I2C_SLAVE_FORCE,
            address as libc::c_ulong,
        )
    };
    if result < 0 {
        return Err(Kx122Error::SelectAddress {
            address,
            source: std::io::Error::last_os_error(),
        });
    }
    Ok(())
}

/// Reads one SMBus byte from `register`.
///
/// This is intentionally synchronous: it is the blocking ioctl body executed
/// by [`crate::runtime::spawn_blocking`]. The async boundary is
/// [`I2cKx122::read_register`], which awaits that helper.
///
/// The `ioctl` is unsafe because it passes a raw file descriptor and a pointer
/// to a stack-owned request. The request is alive for the duration of the call,
/// and its layout is the generated Linux `i2c-dev` UAPI.
fn read_smbus_byte(file: &std::fs::File, register: u8) -> Result<u8, Kx122Error> {
    let mut data = sys::i2c_smbus_data::default();
    let mut request = sys::i2c_smbus_ioctl_data {
        read_write: sys::I2C_SMBUS_READ,
        command: register,
        size: sys::I2C_SMBUS_BYTE_DATA,
        data: &mut data as *mut sys::i2c_smbus_data,
    };
    let result = unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            sys::I2C_SMBUS,
            &mut request as *mut sys::i2c_smbus_ioctl_data,
        )
    };
    if result < 0 {
        return Err(Kx122Error::Ioctl {
            register,
            source: std::io::Error::last_os_error(),
        });
    }
    Ok(unsafe { data.byte })
}

/// Hardware-facing operations the watchdog needs.
///
/// This trait is used through a concrete generic, not a trait object, so it
/// returns native futures instead of using `async_trait`.
pub(crate) trait Kx122Source: Send {
    fn read_stat(&mut self) -> impl Future<Output = Result<u8, Kx122Error>> + Send;
    fn read_ins2(&mut self) -> impl Future<Output = Result<u8, Kx122Error>> + Send;
    fn release_interrupt(&mut self) -> impl Future<Output = Result<u8, Kx122Error>> + Send;
    fn irq_count(&mut self) -> impl Future<Output = Result<u64, Kx122Error>> + Send;
}

impl Kx122Source for I2cKx122 {
    async fn read_stat(&mut self) -> Result<u8, Kx122Error> {
        self.read_register(KX122_STATUS_REG).await
    }

    async fn read_ins2(&mut self) -> Result<u8, Kx122Error> {
        self.read_register(KX122_INS2).await
    }

    async fn release_interrupt(&mut self) -> Result<u8, Kx122Error> {
        self.read_register(KX122_INT_REL).await
    }

    async fn irq_count(&mut self) -> Result<u64, Kx122Error> {
        read_irq_count(IRQ).await.ok_or(Kx122Error::MissingIrq(IRQ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PollState {
    Idle,
    Interrupt,
    Handled,
    Released,
    NotCleared,
}

/// Kobo-only watchdog that releases a latched kx122 interrupt.
pub(crate) struct Kx122LatchTask<S: Kx122Source> {
    address: Kx122Address,
    source: S,
    state: LogOnChange<PollState>,
    errors: LogOnChange<String>,
    not_cleared: bool,
    poll_interval: Duration,
    confirm_delay: Duration,
}

/// Creates the watchdog when a kx122 is present.
pub(crate) async fn system_task() -> Result<Option<impl BackgroundTask>, Kx122Error> {
    let Some(address) = discover(Path::new(SYSFS_ROOT)).await? else {
        return Ok(None);
    };
    let source = I2cKx122::open(address).await?;
    Ok(Some(Kx122LatchTask::new(address, source)))
}

impl<S: Kx122Source> Kx122LatchTask<S> {
    fn new(address: Kx122Address, source: S) -> Self {
        Self {
            address,
            source,
            state: LogOnChange::default(),
            errors: LogOnChange::default(),
            not_cleared: false,
            poll_interval: POLL_INTERVAL,
            confirm_delay: CONFIRM_DELAY,
        }
    }

    async fn poll_once(&mut self, cancel: &CancellationToken) {
        let stat = match self.source.read_stat().await {
            Ok(stat) => stat,
            Err(error) => {
                self.report_error(error);
                return;
            }
        };

        if stat & KX122_STATUS_REG_INT == 0 {
            self.errors.reset();
            self.not_cleared = false;
            self.report(PollState::Idle);
            return;
        }

        if !self.not_cleared {
            self.report(PollState::Interrupt);
        }
        let before = match self.source.irq_count().await {
            Ok(count) => count,
            Err(error) => {
                self.report_error(error);
                return;
            }
        };

        if sleep_unless_cancelled(cancel, self.confirm_delay).await {
            return;
        }

        let stat_after = match self.source.read_stat().await {
            Ok(stat) => stat,
            Err(error) => {
                self.report_error(error);
                return;
            }
        };
        let after = match self.source.irq_count().await {
            Ok(count) => count,
            Err(error) => {
                self.report_error(error);
                return;
            }
        };

        if stat_after & KX122_STATUS_REG_INT == 0 || before != after {
            self.errors.reset();
            self.not_cleared = false;
            self.report(PollState::Handled);
            return;
        }

        let ins2 = match self.source.read_ins2().await {
            Ok(ins2) => ins2,
            Err(error) => {
                self.report_error(error);
                return;
            }
        };
        if let Err(error) = self.source.release_interrupt().await {
            self.report_error(error);
            return;
        }
        let cleared = match self.source.read_stat().await {
            Ok(stat) => stat,
            Err(error) => {
                self.report_error(error);
                return;
            }
        };

        if cleared & KX122_STATUS_REG_INT != 0 {
            if !self.not_cleared {
                self.not_cleared = true;
                tracing::warn!(stat = cleared, "kx122 interrupt remained set after INT_REL");
            }
            self.report(PollState::NotCleared);
            return;
        }

        self.errors.reset();
        self.not_cleared = false;
        tracing::info!(
            stat = stat as u16,
            ins2 = ins2 as u16,
            tps = ins2 & KX122_INS2_TPS != 0,
            irq = IRQ,
            "released latched kx122 interrupt"
        );
        self.report(PollState::Released);
    }

    fn report(&mut self, state: PollState) {
        if self.state.changed(state) {
            tracing::trace!(state = ?state, "kx122 latch watchdog state");
        }
    }

    fn report_error(&mut self, error: Kx122Error) {
        let message = error.to_string();
        if self.errors.changed(message) {
            tracing::warn!(error = %error, "kx122 latch watchdog failed");
        }
    }
}

#[async_trait::async_trait]
impl<S: Kx122Source + 'static> BackgroundTask for Kx122LatchTask<S> {
    fn id(&self) -> TaskId {
        TaskId::Kx122Latch
    }

    async fn run(&mut self, _hub: &Hub, cancel: &CancellationToken) {
        tracing::info!(
            bus = self.address.bus,
            address = self.address.address,
            "kx122 latch recovery active"
        );
        while !cancel.is_cancelled() {
            self.poll_once(cancel).await;
            if sleep_unless_cancelled(cancel, self.poll_interval).await {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::VecDeque;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tempfile::tempdir;

    struct FakeSource {
        stats: VecDeque<Result<u8, Kx122Error>>,
        irqs: VecDeque<Result<u64, Kx122Error>>,
        ins2: Option<Result<u8, Kx122Error>>,
        release: Option<Result<u8, Kx122Error>>,
        released: Arc<AtomicUsize>,
    }

    impl Kx122Source for FakeSource {
        async fn read_stat(&mut self) -> Result<u8, Kx122Error> {
            self.stats.pop_front().expect("stat sequence")
        }

        async fn read_ins2(&mut self) -> Result<u8, Kx122Error> {
            self.ins2.take().expect("ins2 sequence")
        }

        async fn release_interrupt(&mut self) -> Result<u8, Kx122Error> {
            self.released.fetch_add(1, Ordering::Relaxed);
            self.release.take().expect("release sequence")
        }

        async fn irq_count(&mut self) -> Result<u64, Kx122Error> {
            self.irqs.pop_front().expect("irq sequence")
        }
    }

    fn watchdog(source: FakeSource) -> Kx122LatchTask<FakeSource> {
        Kx122LatchTask {
            address: Kx122Address {
                bus: 2,
                address: 0x1e,
            },
            source,
            state: LogOnChange::default(),
            errors: LogOnChange::default(),
            not_cleared: false,
            poll_interval: Duration::ZERO,
            confirm_delay: Duration::ZERO,
        }
    }

    fn sysfs_device(root: &Path, directory: &str, name: &str) {
        let path = root.join(directory);
        fs::create_dir_all(&path).expect("device directory");
        fs::write(path.join("name"), name).expect("device name");
    }

    #[tokio::test]
    async fn latched_interrupt_after_resume_is_released() {
        let released = Arc::new(AtomicUsize::new(0));
        let mut watchdog = watchdog(FakeSource {
            stats: VecDeque::from([Ok(0x10), Ok(0x10), Ok(0x00)]),
            irqs: VecDeque::from([Ok(100), Ok(100)]),
            ins2: Some(Ok(0x01)),
            release: Some(Ok(0x00)),
            released: Arc::clone(&released),
        });

        watchdog.poll_once(&CancellationToken::new()).await;

        assert_eq!(released.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn latched_interrupt_at_startup_is_released() {
        let released = Arc::new(AtomicUsize::new(0));
        let mut watchdog = watchdog(FakeSource {
            stats: VecDeque::from([Ok(0x10), Ok(0x10), Ok(0x00)]),
            irqs: VecDeque::from([Ok(0), Ok(0)]),
            ins2: Some(Ok(0x01)),
            release: Some(Ok(0x00)),
            released: Arc::clone(&released),
        });

        watchdog.poll_once(&CancellationToken::new()).await;

        assert_eq!(released.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn normal_rotation_is_left_to_the_driver() {
        let released = Arc::new(AtomicUsize::new(0));
        let mut watchdog = watchdog(FakeSource {
            stats: VecDeque::from([Ok(0x10), Ok(0x00)]),
            irqs: VecDeque::from([Ok(100), Ok(100)]),
            ins2: None,
            release: None,
            released: Arc::clone(&released),
        });

        watchdog.poll_once(&CancellationToken::new()).await;

        assert_eq!(released.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn interrupt_during_confirmation_is_left_alone() {
        let released = Arc::new(AtomicUsize::new(0));
        let mut watchdog = watchdog(FakeSource {
            stats: VecDeque::from([Ok(0x10), Ok(0x10)]),
            irqs: VecDeque::from([Ok(100), Ok(101)]),
            ins2: None,
            release: None,
            released: Arc::clone(&released),
        });

        watchdog.poll_once(&CancellationToken::new()).await;

        assert_eq!(released.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn read_error_does_not_release() {
        let released = Arc::new(AtomicUsize::new(0));
        let mut watchdog = watchdog(FakeSource {
            stats: VecDeque::from([Err(Kx122Error::MissingIrq(IRQ))]),
            irqs: VecDeque::new(),
            ins2: None,
            release: None,
            released: Arc::clone(&released),
        });

        watchdog.poll_once(&CancellationToken::new()).await;

        assert_eq!(released.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn release_that_does_not_clear_is_reported() {
        let released = Arc::new(AtomicUsize::new(0));
        let mut watchdog = watchdog(FakeSource {
            stats: VecDeque::from([Ok(0x10), Ok(0x10), Ok(0x10)]),
            irqs: VecDeque::from([Ok(100), Ok(100)]),
            ins2: Some(Ok(0x01)),
            release: Some(Ok(0x00)),
            released: Arc::clone(&released),
        });

        watchdog.poll_once(&CancellationToken::new()).await;

        assert_eq!(released.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn not_cleared_history_survives_an_intermediate_interrupt() {
        let released = Arc::new(AtomicUsize::new(0));
        let mut watchdog = watchdog(FakeSource {
            stats: VecDeque::from([Ok(0x10), Ok(0x10), Ok(0x10), Ok(0x10)]),
            irqs: VecDeque::from([Ok(100), Ok(100), Err(Kx122Error::MissingIrq(IRQ))]),
            ins2: Some(Ok(0x01)),
            release: Some(Ok(0x00)),
            released: Arc::clone(&released),
        });

        watchdog.poll_once(&CancellationToken::new()).await;
        assert!(watchdog.not_cleared);

        watchdog.poll_once(&CancellationToken::new()).await;
        assert!(watchdog.not_cleared);
    }

    #[tokio::test]
    async fn not_cleared_resets_after_idle() {
        let released = Arc::new(AtomicUsize::new(0));
        let mut watchdog = watchdog(FakeSource {
            stats: VecDeque::from([Ok(0x10), Ok(0x10), Ok(0x10), Ok(0x00)]),
            irqs: VecDeque::from([Ok(100), Ok(100)]),
            ins2: Some(Ok(0x01)),
            release: Some(Ok(0x00)),
            released: Arc::clone(&released),
        });

        watchdog.poll_once(&CancellationToken::new()).await;
        assert!(watchdog.not_cleared);

        watchdog.poll_once(&CancellationToken::new()).await;
        assert!(!watchdog.not_cleared);
    }

    #[tokio::test]
    async fn valid_kx122_device_is_discovered() {
        let root = tempdir().expect("tempdir");
        sysfs_device(root.path(), "2-001e", "kx122\n");

        assert_eq!(
            discover(root.path()).await.expect("discover"),
            Some(Kx122Address {
                bus: 2,
                address: 0x1e,
            })
        );
    }

    #[tokio::test]
    async fn absent_sensor_is_a_noop() {
        let root = tempdir().expect("tempdir");
        sysfs_device(root.path(), "2-001e", "other\n");

        assert_eq!(discover(root.path()).await.expect("discover"), None);
        assert_eq!(
            discover(&root.path().join("missing"))
                .await
                .expect("discover"),
            None
        );
    }

    #[tokio::test]
    async fn malformed_kx122_device_name_is_an_error() {
        let root = tempdir().expect("tempdir");
        sysfs_device(root.path(), "not-a-device", "kx122\n");

        assert!(matches!(
            discover(root.path()).await,
            Err(Kx122Error::InvalidDeviceName(_))
        ));
    }
}
