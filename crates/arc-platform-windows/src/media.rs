//! The current media session (Windows.Media.Control, Windows 10 1809+):
//! what plays, in which app, and play/pause/next/previous. Event-driven:
//! the watcher calls `on_change` from WinRT threads; the owner then calls
//! [`MediaWatcher::read`] on its own thread.
//!
//! All calls of one watcher must come from the thread that started it (an
//! MTA thread; [`MediaWatcher::start`] initializes COM for it).

use std::collections::HashMap;
use std::sync::Arc;

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::Interface;

use crate::PlatformError;
use crate::shell::{self, ShellTarget};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playback {
    Playing,
    Paused,
    Stopped,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub source_app: String,
    pub source_name: Option<String>,
    pub playback: Playback,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
}

type OnChange = Arc<dyn Fn() + Send + Sync>;

fn winrt(api: &'static str) -> impl Fn(windows::core::Error) -> PlatformError {
    move |e| PlatformError::win32(api, e)
}

/// Handlers registered on one session.
#[derive(Debug)]
struct Subscribed {
    session: Session,
    properties: i64,
    playback: i64,
}

impl Subscribed {
    fn new(session: Session, on_change: &OnChange) -> Result<Self, PlatformError> {
        let (a, b) = (Arc::clone(on_change), Arc::clone(on_change));
        let properties = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                a();
                Ok(())
            }))
            .map_err(winrt("MediaPropertiesChanged"))?;
        let playback = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                b();
                Ok(())
            }))
            .map_err(winrt("PlaybackInfoChanged"))?;
        Ok(Self {
            session,
            properties,
            playback,
        })
    }
}

impl Drop for Subscribed {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.properties);
        let _ = self.session.RemovePlaybackInfoChanged(self.playback);
    }
}

pub struct MediaWatcher {
    manager: Manager,
    tokens: [i64; 2],
    on_change: OnChange,
    subscribed: Option<Subscribed>,
    names: HashMap<String, Option<String>>,
}

impl std::fmt::Debug for MediaWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaWatcher")
            .field("subscribed", &self.subscribed.is_some())
            .finish_non_exhaustive()
    }
}

impl MediaWatcher {
    pub fn start(on_change: impl Fn() + Send + Sync + 'static) -> Result<Self, PlatformError> {
        // SAFETY: initializes COM (MTA) for this thread; S_FALSE (already
        // initialized) is fine. Never uninitialized: the thread owns it.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let manager = Manager::RequestAsync()
            .and_then(|op| op.join())
            .map_err(winrt(
                "GlobalSystemMediaTransportControlsSessionManager::RequestAsync",
            ))?;
        let on_change: OnChange = Arc::new(on_change);
        let (a, b) = (Arc::clone(&on_change), Arc::clone(&on_change));
        let current = manager
            .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                a();
                Ok(())
            }))
            .map_err(winrt("CurrentSessionChanged"))?;
        let sessions = manager
            .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                b();
                Ok(())
            }))
            .map_err(winrt("SessionsChanged"))?;
        Ok(Self {
            manager,
            tokens: [current, sessions],
            on_change,
            subscribed: None,
            names: HashMap::new(),
        })
    }

    /// The current session, following it to the handlers of a new one.
    fn current(&mut self) -> Result<Option<Session>, PlatformError> {
        // No current session is reported as an error (null object).
        let session = self.manager.GetCurrentSession().ok();
        let same = match (&session, &self.subscribed) {
            (Some(s), Some(sub)) => s.as_raw() == sub.session.as_raw() || s == &sub.session,
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.subscribed = None;
            if let Some(s) = &session {
                self.subscribed = Some(Subscribed::new(s.clone(), &self.on_change)?);
            }
        }
        Ok(session)
    }

    fn name_of(&mut self, aumid: &str) -> Option<String> {
        if let Some(name) = self.names.get(aumid) {
            return name.clone();
        }
        let name = shell::display_name(&ShellTarget::AppUserModelId(aumid.to_owned()))
            .ok()
            .filter(|n| !n.trim().is_empty() && n != aumid)
            .or_else(|| fallback_name(aumid));
        if self.names.len() > 64 {
            self.names.clear();
        }
        self.names.insert(aumid.to_owned(), name.clone());
        name
    }

    pub fn read(&mut self) -> Result<Option<MediaInfo>, PlatformError> {
        let Some(session) = self.current()? else {
            return Ok(None);
        };
        let source_app = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let (title, artist) = match session
            .TryGetMediaPropertiesAsync()
            .and_then(|op| op.join())
        {
            Ok(p) => (
                p.Title().map(|s| s.to_string_lossy()).unwrap_or_default(),
                p.Artist().map(|s| s.to_string_lossy()).unwrap_or_default(),
            ),
            Err(_) => (String::new(), String::new()),
        };
        let info = session
            .GetPlaybackInfo()
            .map_err(winrt("GetPlaybackInfo"))?;
        let playback = match info.PlaybackStatus().unwrap_or(Status(0)) {
            Status::Playing => Playback::Playing,
            Status::Paused => Playback::Paused,
            Status::Stopped => Playback::Stopped,
            _ => Playback::Other,
        };
        let controls = info.Controls().ok();
        let enabled = |f: fn(
            &windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls,
        ) -> windows::core::Result<bool>| {
            controls.as_ref().and_then(|c| f(c).ok()).unwrap_or(false)
        };
        let source_name = self.name_of(&source_app);
        Ok(Some(MediaInfo {
            title,
            artist,
            source_app,
            source_name,
            playback,
            can_play_pause: enabled(|c| c.IsPlayPauseToggleEnabled()),
            can_next: enabled(|c| c.IsNextEnabled()),
            can_previous: enabled(|c| c.IsPreviousEnabled()),
        }))
    }

    /// Sends `action` to the current session. Returns false when there is
    /// none or the app refused.
    pub fn act(&mut self, action: MediaAction) -> Result<bool, PlatformError> {
        let Some(session) = self.current()? else {
            return Ok(false);
        };
        let op = match action {
            MediaAction::PlayPause => session.TryTogglePlayPauseAsync(),
            MediaAction::Next => session.TrySkipNextAsync(),
            MediaAction::Previous => session.TrySkipPreviousAsync(),
        };
        op.and_then(|op| op.join()).map_err(winrt("media control"))
    }
}

impl Drop for MediaWatcher {
    fn drop(&mut self) {
        self.subscribed = None;
        let _ = self.manager.RemoveCurrentSessionChanged(self.tokens[0]);
        let _ = self.manager.RemoveSessionsChanged(self.tokens[1]);
    }
}

/// A readable name from an AUMID the shell cannot resolve: desktop apps
/// often report their executable (`Spotify.exe`) or a bare id (`Chrome`).
pub fn fallback_name(aumid: &str) -> Option<String> {
    let base = aumid.rsplit(['\\', '/']).next().unwrap_or(aumid);
    let base = base.split('!').next().unwrap_or(base);
    let base = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base);
    // Packaged family names: `Publisher.App_hash` → `App`.
    let base = base.split('_').next().unwrap_or(base);
    let base = base.rsplit('.').next().unwrap_or(base);
    let mut chars = base.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::fallback_name;

    #[test]
    fn fallback_names() {
        assert_eq!(fallback_name("Spotify.exe").as_deref(), Some("Spotify"));
        assert_eq!(fallback_name("Chrome").as_deref(), Some("Chrome"));
        assert_eq!(
            fallback_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify").as_deref(),
            Some("SpotifyMusic")
        );
        assert_eq!(
            fallback_name("C:\\Apps\\foobar2000.exe").as_deref(),
            Some("Foobar2000")
        );
        assert_eq!(fallback_name(""), None);
    }
}
