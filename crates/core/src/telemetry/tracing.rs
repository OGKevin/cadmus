//! OpenTelemetry integration for exporting logs and traces to OTLP endpoints.
//!
//! This module provides initialization and shutdown functions for OpenTelemetry telemetry
//! when the `otel` feature is enabled. It configures both trace and log exporters that
//! send data to an OTLP-compatible backend.
//!
//! # Architecture
//!
//! The telemetry system uses:
//! - **Tracer Provider**: Exports distributed traces via OTLP HTTP
//! - **Logger Provider**: Exports structured logs via OTLP HTTP  
//! - **Batch Processors**: Buffer and send data asynchronously to minimize overhead
//! - **Resource Attributes**: Attach service metadata to all telemetry data
//!
//! # Configuration
//!
//! The OTLP endpoint can be configured in two ways (environment variable takes precedence):
//! 1. `OTEL_EXPORTER_OTLP_ENDPOINT` environment variable
//! 2. `otlp_endpoint` field in `LoggingSettings`
//!
//! # Example
//!
//! ```no_run
//! use cadmus_core::settings::LoggingSettings;
//! use cadmus_core::telemetry::tracing;
//! use cadmus_core::logging::get_run_id;
//!
//! let mut settings = LoggingSettings::default();
//! settings.otlp_endpoint = Some("http://localhost:4318".to_string());
//!
//! // Initialize telemetry (returns layer for tracing subscriber)
//! let layer = tracing::init_telemetry::<tracing_subscriber::Registry>(&settings, get_run_id())?;
//!
//! // ... application runs ...
//!
//! // Flush and shutdown at exit
//! tracing::shutdown_telemetry();
//! # Ok::<(), anyhow::Error>(())
//! ```

use crate::http;
use crate::settings::LoggingSettings;
use crate::version::get_current_version;
use anyhow::{Context, Error};
use gethostname::gethostname;
use opentelemetry::trace::TracerProvider;
use opentelemetry::{KeyValue, global};
use opentelemetry_otlp::{LogExporter, SpanExporter, WithExportConfig, WithHttpConfig};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::SdkLoggerProvider;
use opentelemetry_sdk::logs::log_processor_with_async_runtime::BatchLogProcessor;
use opentelemetry_sdk::runtime::Tokio;
use opentelemetry_sdk::trace::SdkTracerProvider;
use opentelemetry_sdk::trace::span_processor_with_async_runtime::BatchSpanProcessor;
use std::sync::OnceLock;
use std::time::Duration;
use tracing_subscriber::Layer;

const SERVICE_NAME: &str = "cadmus";
static TRACER_PROVIDER: OnceLock<SdkTracerProvider> = OnceLock::new();
static LOGGER_PROVIDER: OnceLock<SdkLoggerProvider> = OnceLock::new();

/// Debug import scans emit a span per file. The bounded SDK queue drops
/// spans when full; 100k covers a 50k+ file walk with headroom.
#[cfg(debug_assertions)]
const DEBUG_SPAN_QUEUE_SIZE: usize = 100_000;

/// Initializes OpenTelemetry telemetry with trace and log exporters.
///
/// This function sets up:
/// - A tracer provider for distributed tracing
/// - A logger provider for structured log export
/// - Resource attributes identifying the service
///
/// If no OTLP endpoint is configured (via settings or environment variable),
/// this function returns `Ok(None)` and telemetry export is disabled.
///
/// # Arguments
///
/// * `settings` - Logging configuration containing optional OTLP endpoint
/// * `run_id` - Unique identifier for this application run
///
/// # Returns
///
/// Returns an optional `OpenTelemetryTracingBridge` layer that can be added to
/// the tracing subscriber. Returns `None` if OTLP export is not configured.
///
/// # Errors
///
/// Returns an error if:
/// - The OTLP exporter cannot be built
/// - The tracer or logger provider initialization fails
///
/// Each batch processor spawns its upload task with `tokio::spawn` on the
/// runtime that is current here. Application startup calls this from inside
/// [`crate::runtime::enter`].
///
/// # Example
///
/// ```no_run
/// use cadmus_core::settings::LoggingSettings;
/// use cadmus_core::telemetry::tracing::init_telemetry;
///
/// let settings = LoggingSettings {
///     enabled: true,
///     level: "info".to_string(),
///     max_files: 3,
///     directory: "logs".into(),
///     otlp_endpoint: Some("http://localhost:4318".to_string()),
///     pyroscope_endpoint: None,
///     enable_kern_log: false,
///     enable_dbus_log: false,
///     enable_third_party_log: false,
/// };
///
/// let layer = init_telemetry::<tracing_subscriber::Registry>(&settings, "run-123")?;
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn init_telemetry<S>(
    settings: &LoggingSettings,
    run_id: &str,
) -> Result<Option<impl Layer<S> + Send + Sync + 'static>, Error>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a> + Send + Sync,
{
    crate::crypto::init_crypto_provider();

    let endpoint = match otel_endpoint(settings) {
        Some(endpoint) => endpoint,
        None => return Ok(None),
    };

    let hostname = gethostname().to_string_lossy().into_owned();

    let resource = Resource::builder()
        .with_service_name(SERVICE_NAME)
        .with_attributes([
            KeyValue::new("service.version", get_current_version().to_string()),
            KeyValue::new("cadmus.run_id", run_id.to_string()),
            KeyValue::new("hostname", hostname),
        ])
        .build();

    let tracer_provider = build_tracer_provider(&endpoint, resource.clone())?;
    let logger_provider = build_logger_provider(&endpoint, resource)?;

    let tracer_provider = TRACER_PROVIDER.get_or_init(|| tracer_provider);
    let logger_provider = LOGGER_PROVIDER.get_or_init(|| logger_provider);

    global::set_tracer_provider(tracer_provider.clone());

    let tracer = tracer_provider.tracer(SERVICE_NAME);
    let trace_layer = tracing_opentelemetry::layer().with_tracer(tracer);

    let log_layer =
        opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge::new(logger_provider);

    let combined_layer = trace_layer.and_then(log_layer);

    println!(
        "Initialized OpenTelemetry telemetry with endpoint {}",
        endpoint
    );

    Ok(Some(combined_layer))
}

/// Shuts down OpenTelemetry providers and flushes buffered telemetry.
///
/// This function should be called before application exit to ensure all
/// buffered traces and logs are exported to the OTLP endpoint. It:
/// - Shuts down the tracer provider (flushes pending traces)
/// - Shuts down the logger provider (flushes pending logs)  
/// - Cleans up the global tracer provider
///
/// After calling this function, no more telemetry will be exported.
/// This function is idempotent and safe to call multiple times.
///
/// # Example
///
/// ```
/// use cadmus_core::telemetry::tracing::shutdown_telemetry;
///
/// // At application exit
/// shutdown_telemetry();
/// ```
pub fn shutdown_telemetry() {
    let timeout = Duration::from_millis(1500);

    if let Some(provider) = TRACER_PROVIDER.get() {
        super::shutdown::shutdown_with_timeout(
            {
                move || {
                    let _ = provider.shutdown();
                }
            },
            timeout,
        );
    }

    if let Some(provider) = LOGGER_PROVIDER.get() {
        super::shutdown::shutdown_with_timeout(
            {
                move || {
                    let _ = provider.shutdown();
                }
            },
            timeout,
        );
    }
}

/// Determines the OTLP endpoint from settings or environment variables.
///
/// Outside unit tests, `OTEL_EXPORTER_OTLP_ENDPOINT` takes precedence over
/// configuration file settings (devenv sets this for local runs). Under
/// `cfg(test)`, only `settings` is consulted so OTLP exporters are not started
/// from the environment during tests.
///
/// # Arguments
///
/// * `settings` - Logging configuration that may contain an OTLP endpoint
///
/// # Returns
///
/// Returns `Some(endpoint)` if an OTLP endpoint is configured, `None` otherwise.
fn otel_endpoint(settings: &LoggingSettings) -> Option<String> {
    #[cfg(not(test))]
    if let Ok(value) = std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT") {
        return Some(value);
    }

    settings.otlp_endpoint.clone()
}

/// Builds a tracer provider with OTLP HTTP export.
///
/// # Arguments
///
/// * `endpoint` - Base OTLP endpoint URL
/// * `resource` - Resource attributes to attach to all traces
///
/// # Returns
///
/// Returns a configured `SdkTracerProvider` ready for use.
///
/// # Errors
///
/// Returns an error if the OTLP span exporter cannot be built.
fn build_tracer_provider(endpoint: &str, resource: Resource) -> Result<SdkTracerProvider, Error> {
    let exporter = SpanExporter::builder()
        .with_http()
        .with_http_client(http::Client::new()?.into_reqwest())
        .with_endpoint(format!("{}/v1/traces", endpoint.trim_end_matches('/')))
        .with_timeout(Duration::from_secs(3))
        .build()
        .context("can't build otlp span exporter")?;

    let batch_config = opentelemetry_sdk::trace::BatchConfigBuilder::default()
        .with_max_export_batch_size(1024)
        .with_scheduled_delay(Duration::from_millis(500));
    #[cfg(debug_assertions)]
    let batch_config = batch_config.with_max_queue_size(DEBUG_SPAN_QUEUE_SIZE);

    let processor = BatchSpanProcessor::builder(exporter, Tokio)
        .with_batch_config(batch_config.build())
        .build();

    Ok(SdkTracerProvider::builder()
        .with_span_processor(processor)
        .with_resource(resource)
        .build())
}

/// Builds a logger provider with OTLP HTTP export.
///
/// The logger provider exports logs to `<endpoint>/v1/logs`.
///
/// # Arguments
///
/// * `endpoint` - Base OTLP endpoint URL  
/// * `resource` - Resource attributes to attach to all logs
///
/// # Returns
///
/// Returns a configured logger provider ready for use.
///
/// # Errors
///
/// Returns an error if the OTLP log exporter cannot be built.
fn build_logger_provider(endpoint: &str, resource: Resource) -> Result<SdkLoggerProvider, Error> {
    let exporter = LogExporter::builder()
        .with_http()
        .with_http_client(http::Client::new()?.into_reqwest())
        .with_endpoint(format!("{}/v1/logs", endpoint.trim_end_matches('/')))
        .with_timeout(Duration::from_secs(3))
        .build()
        .context("can't build otlp log exporter")?;

    let processor = BatchLogProcessor::builder(exporter, Tokio)
        .with_batch_config(
            opentelemetry_sdk::logs::BatchConfigBuilder::default()
                .with_scheduled_delay(Duration::from_millis(100))
                .build(),
        )
        .build();

    Ok(SdkLoggerProvider::builder()
        .with_log_processor(processor)
        .with_resource(resource)
        .build())
}

#[cfg(test)]
mod tests {
    use super::build_logger_provider;
    use super::build_tracer_provider;
    use opentelemetry::logs::LogRecord as _;
    use opentelemetry::logs::Logger as _;
    use opentelemetry::logs::LoggerProvider as _;
    use opentelemetry::trace::Tracer as _;
    use opentelemetry::trace::TracerProvider as _;
    use opentelemetry_sdk::Resource;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    /// Export bound configured by `build_tracer_provider` and
    /// `build_logger_provider`.
    const EXPORT_TIMEOUT: Duration = Duration::from_secs(3);

    /// Deadline for the four export stages reported by the flush thread.
    ///
    /// Each provider bounds one export at [`EXPORT_TIMEOUT`], and both
    /// `force_flush` and `shutdown` may export, so four bounds plus scheduling
    /// slack cover the most the reporting thread can take before it must have
    /// signalled.
    fn export_report_deadline() -> Duration {
        EXPORT_TIMEOUT * 4 + Duration::from_secs(5)
    }

    /// OTLP requests the stub has received, split by signal path.
    #[derive(Default)]
    struct OtlpRequestCounts {
        traces: AtomicUsize,
        logs: AtomicUsize,
    }

    impl OtlpRequestCounts {
        fn record(&self, path: &str) {
            let counter = if path.starts_with("/v1/traces") {
                &self.traces
            } else if path.starts_with("/v1/logs") {
                &self.logs
            } else {
                return;
            };
            counter.fetch_add(1, Ordering::SeqCst);
        }

        fn traces(&self) -> usize {
            self.traces.load(Ordering::SeqCst)
        }

        fn logs(&self) -> usize {
            self.logs.load(Ordering::SeqCst)
        }
    }

    /// Reads one HTTP request (head plus body), records its signal path, and
    /// answers it with an empty OTLP protobuf success response.
    ///
    /// The count is incremented before the response is written, so a successful
    /// export implies the corresponding request was recorded.
    async fn serve_otlp_request(mut stream: tokio::net::TcpStream, counts: Arc<OtlpRequestCounts>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let mut buffered = Vec::new();
        let mut chunk = [0u8; 1024];
        let head_end = loop {
            let Ok(read) = stream.read(&mut chunk).await else {
                return;
            };
            if read == 0 {
                return;
            }
            buffered.extend_from_slice(&chunk[..read]);
            if let Some(offset) = buffered.windows(4).position(|window| window == b"\r\n\r\n") {
                break offset + 4;
            }
        };

        let head = String::from_utf8_lossy(&buffered[..head_end]);
        let request_path = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or_default()
            .to_owned();
        let content_length = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if !name.eq_ignore_ascii_case("content-length") {
                    return None;
                }
                value.trim().parse::<usize>().ok()
            })
            .unwrap_or(0);

        let mut body_read = buffered.len() - head_end;
        while body_read < content_length {
            let Ok(read) = stream.read(&mut chunk).await else {
                return;
            };
            if read == 0 {
                return;
            }
            body_read += read;
        }

        counts.record(&request_path);

        let _ = stream
            .write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: application/x-protobuf\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            )
            .await;
    }

    /// Accepts OTLP exports until the listener is dropped.
    async fn serve_otlp(listener: tokio::net::TcpListener, counts: Arc<OtlpRequestCounts>) {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve_otlp_request(stream, Arc::clone(&counts)));
        }
    }

    /// The local stub makes both `force_flush` calls succeed and counts the
    /// requests it receives, so the test proves the span and the log actually
    /// reached the exporter on the process runtime the providers were built
    /// with instead of only proving that the reporting thread signalled.
    #[test]
    fn batch_export_runs_on_the_process_runtime() {
        crate::crypto::init_crypto_provider();
        let runtime = crate::runtime::builder().build().expect("process runtime");
        let counts = Arc::new(OtlpRequestCounts::default());
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .expect("bind fake OTLP endpoint");
        let endpoint = format!(
            "http://{}",
            listener.local_addr().expect("fake OTLP endpoint address")
        );
        let server = runtime.spawn(serve_otlp(listener, Arc::clone(&counts)));

        let resource = Resource::builder().with_service_name("cadmus-test").build();
        let (tracer_provider, logger_provider) = runtime.block_on(async {
            let tracer_provider =
                build_tracer_provider(&endpoint, resource.clone()).expect("tracer provider");
            let logger_provider =
                build_logger_provider(&endpoint, resource).expect("logger provider");

            drop(tracer_provider.tracer("cadmus-test").start("export"));

            let logger = logger_provider.logger("cadmus-test");
            let mut record = logger.create_log_record();
            record.set_body("export".into());
            logger.emit(record);

            (tracer_provider, logger_provider)
        });

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let stages = [
                ("tracer force_flush", tracer_provider.force_flush()),
                ("logger force_flush", logger_provider.force_flush()),
                ("tracer shutdown", tracer_provider.shutdown()),
                ("logger shutdown", logger_provider.shutdown()),
            ];
            for (stage, result) in stages {
                tx.send((stage, result)).expect("report export stage");
            }
        });

        for _ in 0..4 {
            let (stage, result) = rx
                .recv_timeout(export_report_deadline())
                .expect("batch export did not finish on the process runtime");
            assert!(result.is_ok(), "{stage} failed: {result:?}");
        }

        assert!(
            counts.traces() > 0,
            "the span export must reach the OTLP stub"
        );
        assert!(counts.logs() > 0, "the log export must reach the OTLP stub");

        server.abort();
    }
}
