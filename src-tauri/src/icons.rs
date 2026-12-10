//! `arc-icon://` — application icons for the frontend (ADR-0003).
//!
//! URL shapes: `http://arc-icon.localhost/pinned/<pin-id>/<pixels>?v=<version>`
//! `/app/<icon-hash>/<pixels>` for running apps the taskbar knows about, and
//! `/audio/<pid>/<pixels>` for apps in the ARC Quick volume mixer, and
//! `/tray/<id>/<pixels>` for icons ARC Tray hosts (rendered by the app).
//! (WebView2 serves custom schemes over `http://<scheme>.localhost`).
//! Only icons of configured pins and of running taskbar apps are served — a
//! page cannot ask for the icon of an arbitrary path. Extraction runs on the
//! shell worker; PNGs are cached
//! in memory, keyed by target and size.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use arc_platform_windows::shell::{self, ShellTarget};
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder, Wry};

use crate::state::AppState;
use crate::taskbar::TaskbarService;

pub const SCHEME: &str = "arc-icon";
const MIN_PX: u32 = 16;
const MAX_PX: u32 = 256;
const MAX_ENTRIES: usize = 256;

/// An icon for a target at a pixel size.
type IconKey = (ShellTarget, u32);

#[derive(Debug, Default)]
pub struct IconCache {
    entries: Mutex<HashMap<IconKey, Arc<Vec<u8>>>>,
}

impl IconCache {
    fn get(&self, key: &IconKey) -> Option<Arc<Vec<u8>>> {
        self.entries.lock().ok()?.get(key).cloned()
    }

    fn put(&self, key: IconKey, png: Arc<Vec<u8>>) {
        if let Ok(mut entries) = self.entries.lock() {
            // Bounded: a full cache is simply dropped and refilled on demand.
            if entries.len() >= MAX_ENTRIES {
                entries.clear();
            }
            entries.insert(key, png);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Source<'a> {
    /// A configured pin, by id.
    Pinned(&'a str),
    /// A running app known to the taskbar, by icon hash.
    App(&'a str),
    /// An app in the ARC Quick volume mixer, by process id.
    Audio(u32),
    /// A notification-area icon ARC Tray hosts, by id.
    Tray(&'a str),
}

/// Parses `/pinned/<id>/<px>` and `/app/<hash>/<px>`.
fn parse_path(path: &str) -> Option<(Source<'_>, u32)> {
    let mut parts = path.trim_start_matches('/').split('/');
    let kind = parts.next()?;
    let id = parts.next()?;
    let px: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let source = match kind {
        "pinned" if arc_core::config::is_valid_pin_id(id) => Source::Pinned(id),
        "app" if id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) => Source::App(id),
        "audio" => Source::Audio(id.parse().ok().filter(|pid| *pid > 0)?),
        "tray" if id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) => Source::Tray(id),
        _ => return None,
    };
    Some((source, px.clamp(MIN_PX, MAX_PX)))
}

fn respond_status(responder: UriSchemeResponder, status: StatusCode) {
    let response = Response::builder().status(status).body(Vec::new());
    if let Ok(response) = response {
        responder.respond(response);
    }
}

pub fn handle(
    ctx: UriSchemeContext<'_, Wry>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let Some((source, px)) = parse_path(request.uri().path()) else {
        return respond_status(responder, StatusCode::BAD_REQUEST);
    };
    let state = ctx.app_handle().state::<AppState>();
    if let Source::Tray(id) = source {
        // Already a PNG, rendered when the app sent the icon.
        return match ctx
            .app_handle()
            .state::<crate::tray_icons::TrayIconsService>()
            .png(id)
        {
            Some(png) => respond_png(responder, &png),
            None => respond_status(responder, StatusCode::NOT_FOUND),
        };
    }
    let target = match source {
        Source::Pinned(id) => state
            .config()
            .dock
            .pinned
            .iter()
            .find(|p| p.id == id)
            .map(|p| crate::dock::shell_target(&p.target)),
        Source::App(hash) => ctx.app_handle().state::<TaskbarService>().icon_target(hash),
        Source::Audio(pid) => ctx
            .app_handle()
            .state::<crate::quick::QuickService>()
            .audio_icon_path(pid)
            .map(ShellTarget::Path),
        Source::Tray(_) => None,
    };
    let Some(target) = target else {
        return respond_status(responder, StatusCode::NOT_FOUND);
    };

    let key = (target, px);
    if let Some(png) = state.icons.get(&key) {
        return respond_png(responder, &png);
    }

    let cache = Arc::clone(&state.icons);
    let queued = state
        .shell
        .submit(move || match shell::icon_png(&key.0, key.1) {
            Ok(png) => {
                let png = Arc::new(png);
                respond_png(responder, &png);
                cache.put(key, png);
            }
            Err(err) => {
                tracing::warn!(target = ?key.0, error = %err, "icon extraction failed");
                respond_status(responder, StatusCode::NOT_FOUND);
            }
        });
    if let Err(err) = queued {
        tracing::warn!(error = %err, "icon request dropped");
    }
}

fn respond_png(responder: UriSchemeResponder, png: &[u8]) {
    let response = Response::builder()
        .header(header::CONTENT_TYPE, "image/png")
        // URLs carry a version derived from the target, so they can be cached.
        .header(header::CACHE_CONTROL, "max-age=86400, immutable")
        .body(png.to_vec());
    if let Ok(response) = response {
        responder.respond(response);
    }
}

#[cfg(test)]
mod tests {
    use super::{Source, parse_path};

    #[test]
    fn valid_paths_parse() {
        assert_eq!(
            parse_path("/pinned/terminal/64"),
            Some((Source::Pinned("terminal"), 64))
        );
        assert_eq!(
            parse_path("/pinned/x/4000"),
            Some((Source::Pinned("x"), 256))
        );
        assert_eq!(parse_path("/pinned/x/1"), Some((Source::Pinned("x"), 16)));
        assert_eq!(
            parse_path("/app/00ff00ff00ff00ff/32"),
            Some((Source::App("00ff00ff00ff00ff"), 32))
        );
    }

    #[test]
    fn hostile_paths_are_rejected() {
        assert_eq!(parse_path("/pinned/../64"), None);
        assert_eq!(parse_path("/pinned/a/b/64"), None);
        assert_eq!(parse_path("/file/C:/x/64"), None);
        assert_eq!(parse_path("/pinned/x/big"), None);
        assert_eq!(parse_path("/pinned/x/64/extra"), None);
        assert_eq!(parse_path("/app/not-a-hash/32"), None);
        assert_eq!(parse_path("/app/00ff00ff00ff00f/32"), None);
    }
}
