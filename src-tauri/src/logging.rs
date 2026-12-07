//! Structured logging to a daily-rotated file (7 files kept), plus stderr in
//! debug builds. Level is controlled by the `ARC_LOG` environment variable
//! using `tracing` filter syntax, e.g. `ARC_LOG=debug`.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer, Registry, fmt};

const DEFAULT_FILTER: &str = "info,arc_app=debug,arc_core=debug,arc_platform_windows=debug";

/// Initializes logging. The returned guard flushes the file writer when
/// dropped, so it must live until the process exits.
pub fn init(log_dir: &Path) -> Option<WorkerGuard> {
    let filter =
        || EnvFilter::try_from_env("ARC_LOG").unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));
    let mut layers: Vec<Box<dyn Layer<Registry> + Send + Sync>> = Vec::new();

    if cfg!(debug_assertions) {
        layers.push(
            fmt::layer()
                .with_writer(std::io::stderr)
                .with_filter(filter())
                .boxed(),
        );
    }

    let file = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("arc")
        .filename_suffix("log")
        .max_log_files(7)
        .build(log_dir);

    let (guard, file_error) = match file {
        Ok(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            layers.push(
                fmt::layer()
                    .with_ansi(false)
                    .with_writer(writer)
                    .with_filter(filter())
                    .boxed(),
            );
            (Some(guard), None)
        }
        Err(err) => (None, Some(err)),
    };

    tracing_subscriber::registry().with(layers).init();

    match file_error {
        None => tracing::info!(dir = %log_dir.display(), "file logging enabled"),
        Some(err) => {
            tracing::error!(dir = %log_dir.display(), error = %err, "file logging unavailable")
        }
    }
    guard
}

/// Logs panics through `tracing` before the default hook runs, so crashes
/// end up in the log file even in release builds without a console.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        if arc_widgets::runtime::panic_is_contained() {
            tracing::error!(panic = %info, "widget data provider panicked (contained, it restarts)");
        } else {
            tracing::error!(panic = %info, %backtrace, "ARC panicked");
        }
        previous(info);
    }));
}
