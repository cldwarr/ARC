//! Shared WebView2 settings.
//!
//! All ARC windows share one WebView2 environment (one user data folder), so
//! they must pass identical browser arguments — otherwise the second window
//! fails to start. Every window builder therefore takes its arguments from
//! [`browser_args`].

use std::sync::OnceLock;

/// wry's defaults (Tauri drops them as soon as custom arguments are given),
/// plus `--disable-gpu`: ARC windows are small, mostly static surfaces, and
/// without the GPU process the Dock's WebView2 tree drops from ~183 MB to
/// ~111 MB private with no visible difference and no idle CPU increase
/// (docs/performance/baseline.md, Phase 4).
const DEFAULT_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-gpu";

/// Diagnostic override, appended to the defaults. Used to measure the effect
/// of Chromium switches on memory without rebuilding; not a user setting.
const ENV_EXTRA_ARGS: &str = "ARC_WEBVIEW_ARGS";

pub fn browser_args() -> &'static str {
    static ARGS: OnceLock<String> = OnceLock::new();
    ARGS.get_or_init(|| {
        let extra = std::env::var(ENV_EXTRA_ARGS).unwrap_or_default();
        let args = if extra.trim().is_empty() {
            DEFAULT_ARGS.to_owned()
        } else {
            format!("{DEFAULT_ARGS} {}", extra.trim())
        };
        tracing::info!(args, "WebView2 browser arguments");
        args
    })
}
