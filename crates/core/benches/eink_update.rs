//! Raw e-ink update benchmark for Kobo panels.
//!
//! Submits updates through the benchmark-only raw framebuffer hooks over every
//! waveform, dithering mode, region size, colour-processing setting and wait
//! policy in the matrix. Runs only on a Kobo e-ink framebuffer, and refuses to
//! start while Cadmus or Nickel is running unless `--force` is passed.
//!
//! Output goes to `CADMUS_BENCH_DIR/report/`:
//!
//! - `device.json`: model, mark, resolution, bit depth, driver family and colour support.
//! - `hwtcon_record.json`: the driver's stage records for the bench's own updates.
//! - `eink_update_stages.json`: per-case stage times and the skipped cases.
//!
//! Options: `--force` runs while the app is alive, `--list` prints the case names
//! without touching the panel, and a bare argument filters case names by substring.
//! `--noplot`, `--bench` and `-n` are accepted and ignored.
//!
//! Case names are `<waveform>/<dither>/<size>/<cfa>/<wait>`, for example
//! `du/none/strip/cfa_on/wait_complete`.
//!
//! Waveforms: `a2` (A2), `a2_pen` (A2 with `HWTCON_FLAG_FORCE_A2_OUTPUT`, the pen
//! path `UpdateMode::FastMono` uses on MediaTek), `du`, `gl16`, `gc16`.
//!
//! Dithering modes are the MediaTek Y8 families, passed as the update's
//! `dither_mode`. Values come from FBInk `eink/mtk-kobo.h` and KOReader
//! `ffi/mxcfb_kobo_h.lua`: `none` sends 0, `y8_y1_s`/`y8_y4_s` are the base
//! modes, and `y8_y1_q`/`y8_y4_q` and `y8_y1_b`/`y8_y4_b` are the Q and B
//! variants of the same two conversions.
//!
//! Sizes: `small` is a 200 px square at the centre, `strip` is the full width by
//! 160 px at the vertical centre (slider-sized), and `full` is the whole screen.
//!
//! Colour processing: `cfa_on` sends no extra flag, `cfa_off` sends
//! `HWTCON_FLAG_CFA_SKIP`. `cfa_off` is skipped on panels without colour.
//!
//! Wait policies: `wait_none` times the update call only, `wait_submission`
//! adds the driver's submission wait, and `wait_complete` adds the completion
//! wait. Stages that a case does not reach are recorded as `not measured`.
//! Every sample waits for its update to complete before the next one, outside
//! the timed region: back-to-back updates without waiting flood the driver's
//! queue, which hung a Libra Colour until its watchdog rebooted it.
//!
//! Each sample alternates a stripe pattern and a grey ramp, drawn before the
//! timed call. Cases the driver rejects are reported as skipped, with the reason.
//! When the bench ends, through `Drop` or an error, a full GC16 refresh of a white
//! screen leaves the panel clean.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use cadmus_core::device::AppDevice;
use cadmus_core::framebuffer::{
    BLACK, Color, Framebuffer, HWTCON_FLAG_CFA_SKIP, HWTCON_FLAG_FORCE_A2_OUTPUT,
    HWTCON_FLAG_USE_DITHERING_Y8_Y1_B, HWTCON_FLAG_USE_DITHERING_Y8_Y1_Q,
    HWTCON_FLAG_USE_DITHERING_Y8_Y1_S, HWTCON_FLAG_USE_DITHERING_Y8_Y4_B,
    HWTCON_FLAG_USE_DITHERING_Y8_Y4_Q, HWTCON_FLAG_USE_DITHERING_Y8_Y4_S, HWTCON_WAVEFORM_MODE_A2,
    HWTCON_WAVEFORM_MODE_DU, HWTCON_WAVEFORM_MODE_GC16, HWTCON_WAVEFORM_MODE_GL16,
    KoboFramebuffer1, WHITE,
};
use cadmus_core::geom::{Point, Rectangle};
use criterion::Criterion;
use serde_json::{Value, json};

const BENCH_DIR_VAR: &str = "CADMUS_BENCH_DIR";
const HWTCON_DIR: &str = "/proc/hwtcon";
const SMALL_SIDE: i32 = 200;
const STRIP_HEIGHT: i32 = 160;
const STRIPE_WIDTH: i32 = 8;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_signal(_signal: libc::c_int) {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

fn install_signal_handlers() -> Result<()> {
    let handler: extern "C" fn(libc::c_int) = handle_signal;
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = handler as *const () as libc::sighandler_t;
    action.sa_flags = libc::SA_RESTART;
    unsafe {
        libc::sigemptyset(&mut action.sa_mask);
        for signal in [libc::SIGINT, libc::SIGTERM] {
            if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
                return Err(std::io::Error::last_os_error())
                    .with_context(|| format!("installing handler for signal {signal}"));
            }
        }
    }
    Ok(())
}

fn check_interrupted() -> Result<()> {
    if INTERRUPTED.load(Ordering::SeqCst) {
        bail!("interrupted by signal");
    }
    Ok(())
}

/// Command-line options parsed from the benchmark's arguments.
#[derive(Default)]
struct Options {
    force: bool,
    list: bool,
    filter: Option<String>,
}

impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self> {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--force" => options.force = true,
                "--list" => options.list = true,
                "--bench" | "--noplot" | "-n" => {}
                _ if arg.starts_with('-') => {
                    bail!(
                        "unknown option `{arg}`; supported: --force, --list, --noplot, --bench, -n"
                    )
                }
                _ => options.filter = Some(arg),
            }
        }
        Ok(options)
    }
}

/// hwtcon waveform mode submitted for each case.
#[derive(Clone, Copy)]
enum Waveform {
    /// A2 waveform.
    A2,
    /// A2 waveform with `HWTCON_FLAG_FORCE_A2_OUTPUT`.
    A2Pen,
    /// DU waveform.
    Du,
    /// GL16 waveform.
    Gl16,
    /// GC16 waveform.
    Gc16,
}

impl Waveform {
    const ALL: [Self; 5] = [Self::A2, Self::A2Pen, Self::Du, Self::Gl16, Self::Gc16];

    fn name(self) -> &'static str {
        match self {
            Self::A2 => "a2",
            Self::A2Pen => "a2_pen",
            Self::Du => "du",
            Self::Gl16 => "gl16",
            Self::Gc16 => "gc16",
        }
    }

    fn mode(self) -> u32 {
        match self {
            Self::A2 | Self::A2Pen => HWTCON_WAVEFORM_MODE_A2,
            Self::Du => HWTCON_WAVEFORM_MODE_DU,
            Self::Gl16 => HWTCON_WAVEFORM_MODE_GL16,
            Self::Gc16 => HWTCON_WAVEFORM_MODE_GC16,
        }
    }

    fn flags(self) -> u32 {
        match self {
            Self::A2Pen => HWTCON_FLAG_FORCE_A2_OUTPUT,
            _ => 0,
        }
    }
}

/// A MediaTek Y8 dithering mode passed as the update's `dither_mode`.
#[derive(Clone, Copy)]
struct Dither {
    /// Report name of the mode.
    name: &'static str,
    /// `HWTCON_FLAG_USE_DITHERING_*` value, or `0` for no dithering.
    mode: u32,
}

const DITHERS: [Dither; 7] = [
    Dither {
        name: "none",
        mode: 0,
    },
    Dither {
        name: "y8_y1_s",
        mode: HWTCON_FLAG_USE_DITHERING_Y8_Y1_S,
    },
    Dither {
        name: "y8_y4_s",
        mode: HWTCON_FLAG_USE_DITHERING_Y8_Y4_S,
    },
    Dither {
        name: "y8_y1_q",
        mode: HWTCON_FLAG_USE_DITHERING_Y8_Y1_Q,
    },
    Dither {
        name: "y8_y4_q",
        mode: HWTCON_FLAG_USE_DITHERING_Y8_Y4_Q,
    },
    Dither {
        name: "y8_y1_b",
        mode: HWTCON_FLAG_USE_DITHERING_Y8_Y1_B,
    },
    Dither {
        name: "y8_y4_b",
        mode: HWTCON_FLAG_USE_DITHERING_Y8_Y4_B,
    },
];

/// Region size the benchmark updates.
#[derive(Clone, Copy)]
enum Size {
    /// 200 px square at the centre of the screen.
    Small,
    /// Full screen width by 160 px at the vertical centre.
    Strip,
    /// Whole screen.
    Full,
}

impl Size {
    const ALL: [Self; 3] = [Self::Small, Self::Strip, Self::Full];

    fn name(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Strip => "strip",
            Self::Full => "full",
        }
    }

    fn rect(self, width: u32, height: u32) -> Rectangle {
        let (width, height) = (width as i32, height as i32);
        let (region_width, region_height) = match self {
            Self::Small => (SMALL_SIDE.min(width), SMALL_SIDE.min(height)),
            Self::Strip => (width, STRIP_HEIGHT.min(height)),
            Self::Full => (width, height),
        };
        let x = (width - region_width) / 2;
        let y = (height - region_height) / 2;
        Rectangle::new(
            Point::new(x, y),
            Point::new(x + region_width, y + region_height),
        )
    }
}

/// Whether the hwtcon driver's colour filter array conversion runs.
///
/// CFA (colour filter array): on Kaleido colour panels the hwtcon driver
/// converts each update's pixels for the panel's colour filter. `On` lets it
/// run; `Off` sets `HWTCON_FLAG_CFA_SKIP` to skip it.
#[derive(Clone, Copy)]
enum Cfa {
    /// Let the driver run the colour filter array conversion.
    On,
    /// Set `HWTCON_FLAG_CFA_SKIP` to skip the colour filter array conversion.
    Off,
}

impl Cfa {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    fn name(self) -> &'static str {
        match self {
            Self::On => "cfa_on",
            Self::Off => "cfa_off",
        }
    }

    fn flag(self) -> u32 {
        match self {
            Self::On => 0,
            Self::Off => HWTCON_FLAG_CFA_SKIP,
        }
    }
}

/// Which driver stages the timed region includes.
#[derive(Clone, Copy)]
enum Wait {
    /// Times only the `send_update_raw` call.
    NoWait,
    /// Times the call plus waiting for the driver to accept the submission.
    Submitted,
    /// Times the call plus the submission and completion waits.
    Complete,
}

impl Wait {
    const ALL: [Self; 3] = [Self::NoWait, Self::Submitted, Self::Complete];

    fn name(self) -> &'static str {
        match self {
            Self::NoWait => "wait_none",
            Self::Submitted => "wait_submission",
            Self::Complete => "wait_complete",
        }
    }
}

/// Pixel pattern drawn into the update region before each timed call.
#[derive(Clone, Copy)]
enum Pattern {
    /// Alternating vertical black and white stripes.
    Stripes,
    /// Horizontal grey ramp from black to white across the region.
    GreyRamp,
}

/// One combination of waveform, dithering, size, colour processing, and wait policy.
#[derive(Clone, Copy)]
struct Case {
    waveform: Waveform,
    dither: Dither,
    size: Size,
    cfa: Cfa,
    wait: Wait,
}

impl Case {
    fn name(&self) -> String {
        format!(
            "{}/{}/{}/{}/{}",
            self.waveform.name(),
            self.dither.name,
            self.size.name(),
            self.cfa.name(),
            self.wait.name()
        )
    }

    fn flags(&self) -> u32 {
        self.waveform.flags() | self.cfa.flag()
    }

    fn unsupported(&self, colour: bool) -> Option<&'static str> {
        (matches!(self.cfa, Cfa::Off) && !colour).then_some("panel has no colour processing")
    }
}

fn matrix() -> Vec<Case> {
    let mut cases = Vec::new();
    for waveform in Waveform::ALL {
        for dither in DITHERS {
            for size in Size::ALL {
                for cfa in Cfa::ALL {
                    for wait in Wait::ALL {
                        cases.push(Case {
                            waveform,
                            dither,
                            size,
                            cfa,
                            wait,
                        });
                    }
                }
            }
        }
    }
    cases
}

fn fill<F: Framebuffer + ?Sized>(framebuffer: &mut F, rect: &Rectangle, pattern: Pattern) {
    let span = (rect.max.x - rect.min.x).max(1);
    for y in rect.min.y..rect.max.y {
        for x in rect.min.x..rect.max.x {
            let color = match pattern {
                Pattern::Stripes => {
                    if (x / STRIPE_WIDTH) % 2 == 0 {
                        BLACK
                    } else {
                        WHITE
                    }
                }
                Pattern::GreyRamp => Color::Gray(((x - rect.min.x) * 255 / span) as u8),
            };
            framebuffer.set_pixel(x as u32, y as u32, color);
        }
    }
}

/// Durations of one measured update submission.
#[derive(Clone, Copy)]
struct StageSample {
    /// Time spent inside `send_update_raw`, written as `call_ns`.
    call: Duration,
    /// Time from the start of the call until the driver accepted the
    /// submission, written as `accepted_ns`.
    accepted: Option<Duration>,
    /// Time from the start of the call until the driver completed the update,
    /// written as `finished_ns`.
    finished: Option<Duration>,
}

/// Parses the marker field of a driver record line.
fn record_marker(line: &str) -> Option<u32> {
    line.split_whitespace()
        .filter_map(|token| token.strip_prefix("marker:"))
        .find_map(|value| value.parse().ok())
}

/// Returns a per-invocation marker base with room for marker increments.
fn invocation_marker() -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_nanos()).ok())
        .unwrap_or(0);
    let base = 1_000_000u64 + (nanos % 1_000_000_000u64);
    u32::try_from(base).unwrap_or(1_000_000)
}

/// Benchmark state: runtime, panel framebuffer, report metadata, and update markers.
struct Session {
    runtime: tokio::runtime::Runtime,
    framebuffer: KoboFramebuffer1,
    report: Value,
    colour: bool,
    markers: BTreeSet<u32>,
    outstanding: Option<u32>,
    turn: u64,
}

impl Session {
    fn open() -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("starting the runtime")?;
        let mut panel = runtime
            .block_on(AppDevice::bench_panel())
            .map_err(|error| {
                anyhow!("eink_update only runs on a Kobo e-ink framebuffer: {error:#}")
            })?;
        panel.framebuffer.set_next_marker(invocation_marker());
        let colour = panel.color_samples > 1;
        let (width, height) = panel.framebuffer.dims();
        let report = json!({
            "model": panel.model.to_string(),
            "mark": panel.mark,
            "driver_family": if Path::new(HWTCON_DIR).exists() { "mediatek-hwtcon" } else { "unknown" },
            "width": width,
            "height": height,
            "bits_per_pixel": panel.framebuffer.bits_per_pixel(),
            "colour": colour,
            "colour_samples": panel.color_samples,
        });
        Ok(Self {
            runtime,
            framebuffer: panel.framebuffer,
            report,
            colour,
            markers: BTreeSet::new(),
            outstanding: None,
            turn: 0,
        })
    }

    fn probe(&mut self, case: &Case) -> Result<Option<String>> {
        let Self {
            runtime,
            framebuffer,
            markers,
            outstanding,
            ..
        } = self;
        let (width, height) = framebuffer.dims();
        let rect = case.size.rect(width, height);
        fill(framebuffer, &rect, Pattern::Stripes);
        let token = match framebuffer.send_update_raw(
            &rect,
            case.waveform.mode(),
            case.dither.mode,
            case.flags(),
        ) {
            Ok(token) => token,
            Err(error) => return Ok(Some(format!("driver rejected the update: {error:#}"))),
        };
        markers.insert(token);
        *outstanding = Some(token);
        runtime
            .block_on(framebuffer.wait(token))
            .map_err(|error| anyhow!("driver failed the update: {error:#}"))?;
        *outstanding = None;
        Ok(None)
    }

    fn measure(
        &mut self,
        case: &Case,
        iterations: u64,
        samples: &mut Vec<StageSample>,
    ) -> Result<Duration> {
        let Self {
            runtime,
            framebuffer,
            markers,
            outstanding,
            turn,
            ..
        } = self;
        let (width, height) = framebuffer.dims();
        let rect = case.size.rect(width, height);
        let mut total = Duration::ZERO;
        for _ in 0..iterations {
            check_interrupted()?;
            let pattern = if *turn % 2 == 0 {
                Pattern::Stripes
            } else {
                Pattern::GreyRamp
            };
            *turn += 1;
            fill(framebuffer, &rect, pattern);
            let start = Instant::now();
            let token = framebuffer.send_update_raw(
                &rect,
                case.waveform.mode(),
                case.dither.mode,
                case.flags(),
            )?;
            let call = start.elapsed();
            markers.insert(token);
            *outstanding = Some(token);
            let mut timed = call;
            let mut accepted = None;
            let mut finished = None;
            if !matches!(case.wait, Wait::NoWait) {
                if let Err(error) = runtime.block_on(framebuffer.wait_for_submission(token)) {
                    if runtime.block_on(framebuffer.wait(token)).is_ok() {
                        *outstanding = None;
                    }
                    return Err(error);
                }
                let elapsed = start.elapsed();
                accepted = Some(elapsed);
                if matches!(case.wait, Wait::Submitted) {
                    timed = elapsed;
                }
            }
            runtime.block_on(framebuffer.wait(token))?;
            *outstanding = None;
            if matches!(case.wait, Wait::Complete) {
                let elapsed = start.elapsed();
                finished = Some(elapsed);
                timed = elapsed;
            }
            total += timed;
            samples.push(StageSample {
                call,
                accepted,
                finished,
            });
            check_interrupted()?;
        }
        Ok(total)
    }

    fn hwtcon_record(&self, enabled: &Result<(), String>) -> Value {
        match enabled {
            Err(reason) => json!({ "available": false, "reason": reason }),
            Ok(()) => match fs::read_to_string(format!("{HWTCON_DIR}/record")) {
                Ok(text) => {
                    let lines: Vec<&str> = text
                        .lines()
                        .filter(|line| {
                            record_marker(line).is_some_and(|marker| self.markers.contains(&marker))
                        })
                        .collect();
                    json!({ "available": true, "markers": self.markers, "lines": lines })
                }
                Err(error) => json!({
                    "available": false,
                    "reason": format!("reading {HWTCON_DIR}/record: {error}"),
                }),
            },
        }
    }

    fn white_screen(&mut self) -> Result<()> {
        let Self {
            runtime,
            framebuffer,
            outstanding,
            ..
        } = self;
        if let Some(token) = outstanding.take() {
            runtime.block_on(framebuffer.wait(token)).map_err(|error| {
                anyhow!("waiting for the outstanding update {token} before cleanup: {error:#}")
            })?;
        }
        let (width, height) = framebuffer.dims();
        let rect = Size::Full.rect(width, height);
        framebuffer.clear(WHITE);
        let token = framebuffer.send_update_raw(&rect, HWTCON_WAVEFORM_MODE_GC16, 0, 0)?;
        *outstanding = Some(token);
        runtime.block_on(framebuffer.wait(token))?;
        *outstanding = None;
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Err(error) = self.white_screen() {
            eprintln!("eink_update: white-screen cleanup failed: {error:#}");
            std::process::exit(1);
        }
    }
}

fn running_app() -> Option<String> {
    fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let comm = fs::read_to_string(entry.path().join("comm")).ok()?;
        let name = comm.trim();
        matches!(name, "cadmus" | "nickel").then(|| name.to_owned())
    })
}

fn enable_record() -> Result<(), String> {
    fs::write(format!("{HWTCON_DIR}/cmd"), "fs_record 1")
        .map_err(|error| format!("writing {HWTCON_DIR}/cmd: {error}"))
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

fn stage_value(sample: &StageSample) -> Value {
    json!({
        "call_ns": nanos(sample.call),
        "accepted_ns": sample.accepted.map_or_else(|| json!("not measured"), |time| json!(nanos(time))),
        "finished_ns": sample.finished.map_or_else(|| json!("not measured"), |time| json!(nanos(time))),
    })
}

fn stages_report(stages: &BTreeMap<String, Vec<StageSample>>, skipped: Vec<Value>) -> Value {
    let cases: BTreeMap<&String, Vec<Value>> = stages
        .iter()
        .map(|(name, samples)| (name, samples.iter().map(stage_value).collect()))
        .collect();
    json!({ "cases": cases, "skipped": skipped })
}

fn write_json(dir: &Path, name: &str, value: &Value) -> Result<()> {
    let path = dir.join(name);
    fs::write(&path, serde_json::to_string_pretty(value)?)
        .with_context(|| format!("writing {}", path.display()))
}

fn report_dir() -> Result<PathBuf> {
    let base = PathBuf::from(
        std::env::var_os(BENCH_DIR_VAR)
            .ok_or_else(|| anyhow!("set {BENCH_DIR_VAR} to the benchmark output directory"))?,
    );
    let dir = base.join("report");
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// Whether the arguments ask Criterion to render a report from stored samples.
fn is_offline_report(args: &[String]) -> bool {
    args.iter()
        .any(|arg| arg == "--load-baseline" || arg.starts_with("--load-baseline="))
}

/// Renders Criterion's report from copied samples without touching the panel.
///
/// `CRITERION_HOME` must be set: the run manifest is read from
/// `report/eink_update_stages.json` beside that directory, and only cases
/// listed in its `cases` object are registered with Criterion.
fn offline_report() -> Result<()> {
    let criterion_home = std::env::var("CRITERION_HOME")
        .context("set CRITERION_HOME to the Criterion output directory")?;
    let manifest_path = Path::new(&criterion_home)
        .parent()
        .context("CRITERION_HOME has no parent directory")?
        .join("report/eink_update_stages.json");
    let text = fs::read_to_string(&manifest_path)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    let manifest: Value = serde_json::from_str(&text)
        .with_context(|| format!("parsing {}", manifest_path.display()))?;
    let cases = manifest
        .get("cases")
        .and_then(Value::as_object)
        .with_context(|| format!("{} has no cases object", manifest_path.display()))?;
    let mut criterion = Criterion::default().with_plots().configure_from_args();
    for case in matrix().into_iter().filter(|case| {
        let name = case.name();
        cases.contains_key(&name)
    }) {
        let name = case.name();
        criterion.bench_function(&name, |bencher| {
            bencher.iter_custom(|_| Duration::ZERO);
        });
    }
    criterion.final_summary();
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if is_offline_report(&args) {
        return offline_report();
    }
    install_signal_handlers()?;
    let options = Options::parse(args.into_iter())?;
    let cases = matrix();
    if options.list {
        for case in &cases {
            println!("{}", case.name());
        }
        return Ok(());
    }
    if let Some(app) = running_app().filter(|_| !options.force) {
        bail!("{app} is running; stop it first or pass --force");
    }
    let dir = report_dir()?;

    let mut session = Session::open()?;
    write_json(&dir, "device.json", &session.report)?;
    let record_enabled = enable_record();

    let mut criterion = Criterion::default()
        .sample_size(10)
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2))
        .without_plots();
    let mut stages: BTreeMap<String, Vec<StageSample>> = BTreeMap::new();
    let mut skipped = Vec::new();
    let mut failure: Option<anyhow::Error> = None;

    for case in &cases {
        if failure.is_none() {
            failure = check_interrupted().err();
        }
        if failure.is_some() {
            break;
        }
        let name = case.name();
        if !options
            .filter
            .as_deref()
            .is_none_or(|filter| name.contains(filter))
        {
            continue;
        }
        let reason = match case.unsupported(session.colour) {
            Some(reason) => Some(reason.to_owned()),
            None => match session.probe(case) {
                Ok(reason) => reason,
                Err(error) => {
                    failure = Some(error);
                    None
                }
            },
        };
        if failure.is_some() {
            break;
        }
        if let Some(reason) = reason {
            eprintln!("skipping {name}: {reason}");
            skipped.push(json!({ "case": name, "reason": reason }));
            failure = check_interrupted().err();
            if failure.is_some() {
                break;
            }
            continue;
        }
        let samples = stages.entry(name.clone()).or_default();
        criterion.bench_function(&name, |bencher| {
            bencher.iter_custom(|iterations| {
                if failure.is_some() {
                    return Duration::ZERO;
                }
                match session.measure(case, iterations, samples) {
                    Ok(elapsed) => elapsed,
                    Err(error) => {
                        if failure.is_none() {
                            failure = Some(error);
                        }
                        Duration::ZERO
                    }
                }
            })
        });
        if failure.is_none() {
            failure = check_interrupted().err();
        }
        if failure.is_some() {
            break;
        }
    }

    write_json(
        &dir,
        "hwtcon_record.json",
        &session.hwtcon_record(&record_enabled),
    )?;
    write_json(
        &dir,
        "eink_update_stages.json",
        &stages_report(&stages, skipped),
    )?;
    criterion.final_summary();
    failure.map_or(Ok(()), Err)
}
