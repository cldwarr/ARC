//! ARC Widgets in the app: resolves the configured instances, runs the data
//! providers they need (`arc-widgets::runtime`) with the Windows sources from
//! `arc-platform-windows`, and publishes their data to every Dock.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use arc_contracts::{
    ArcConfig, ErrorCode, IpcError, MediaPlayback, MediaSession, MediaState, SystemMetrics,
    WIDGET_SDK_VERSION, WhenHidden, WidgetCommand, WidgetData, WidgetInstance, WidgetPayload,
    WidgetPresentation, WidgetProviderId, WidgetsSnapshot, events,
};
use arc_platform_windows::media::{self, MediaAction, MediaWatcher};
use arc_platform_windows::metrics;
use arc_widgets::manager;
use arc_widgets::permissions;
use arc_widgets::registry::WidgetRegistry;
use arc_widgets::runtime::{
    Polling, Provider, ProviderContext, ProviderError, ProviderFactory, RestartPolicy, Sink,
    Supervisor, Wake, Waker,
};
use tauri::{AppHandle, Manager};

use crate::dock;

/// System Monitor refresh while a Dock is on screen.
const METRICS_INTERVAL: Duration = Duration::from_secs(2);
/// The media provider re-reads at least this often (missed events).
const MEDIA_REFRESH: Duration = Duration::from_secs(30);
/// Longest title or artist sent to the Dock.
const MAX_MEDIA_TEXT: usize = 256;
/// Queued media actions beyond this are dropped (a stuck provider).
const MAX_MEDIA_ACTIONS: usize = 8;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Commands for the media provider, executed on its own (MTA) thread.
#[derive(Debug, Default)]
struct MediaControl {
    actions: Mutex<VecDeque<MediaAction>>,
    waker: Mutex<Option<Waker>>,
}

#[derive(Debug, Default)]
struct Inner {
    instances: Vec<WidgetInstance>,
    supervisors: BTreeMap<WidgetProviderId, Supervisor>,
    docks_visible: bool,
}

#[derive(Debug)]
pub struct WidgetsService {
    app: AppHandle,
    registry: WidgetRegistry,
    inner: Mutex<Inner>,
    media: Arc<MediaControl>,
}

impl WidgetsService {
    pub fn start(app: AppHandle, config: &ArcConfig) -> Self {
        let service = Self {
            app,
            registry: WidgetRegistry::with_builtins(),
            inner: Mutex::new(Inner {
                docks_visible: true,
                ..Inner::default()
            }),
            media: Arc::default(),
        };
        service.sync(config);
        service
    }

    pub fn registry(&self) -> &WidgetRegistry {
        &self.registry
    }

    /// Whether `instance` exists and its widget has an Expanded view.
    pub fn has_expanded(&self, instance: &str) -> bool {
        lock(&self.inner)
            .instances
            .iter()
            .find(|i| i.id == instance)
            .and_then(|i| self.registry.get(&i.widget))
            .is_some_and(|m| m.presentations.contains(&WidgetPresentation::Expanded))
    }

    /// Whether `provider` pauses while no Dock is visible: only if every
    /// widget reading from it asks for that.
    fn pauses(&self, instances: &[WidgetInstance], provider: WidgetProviderId) -> bool {
        instances
            .iter()
            .filter_map(|i| self.registry.get(&i.widget))
            .filter(|m| m.provider == Some(provider))
            .all(|m| m.update.when_hidden == WhenHidden::Pause)
    }

    /// Applies the configured widgets: starts and stops providers, and tells
    /// the Docks when the instances changed.
    pub fn sync(&self, config: &ArcConfig) {
        let (instances, corrections) = manager::resolve(&config.widgets, &self.registry);
        for c in &corrections {
            tracing::warn!(instance = %c.instance, reason = %c.reason, "widget configuration corrected");
        }
        let needed = manager::needed_providers(&instances, &self.registry);
        let mut inner = lock(&self.inner);
        inner.supervisors.retain(|id, _| {
            let keep = needed.contains(id);
            if !keep {
                tracing::info!(provider = ?id, "widget data provider stopped (no widget uses it)");
            }
            keep
        });
        for provider in needed {
            let active = inner.docks_visible || !self.pauses(&instances, provider);
            if let Some(sup) = inner.supervisors.get(&provider) {
                sup.set_active(active);
                continue;
            }
            match Supervisor::spawn(
                provider,
                self.factory(provider),
                RestartPolicy::default(),
                self.sink(),
                active,
            ) {
                Ok(sup) => {
                    tracing::info!(?provider, active, "widget data provider started");
                    inner.supervisors.insert(provider, sup);
                }
                Err(err) => {
                    tracing::error!(?provider, error = %err, "cannot start widget data provider")
                }
            }
        }
        let changed = inner.instances != instances;
        inner.instances = instances.clone();
        drop(inner);
        if changed {
            dock::emit_to_docks(&self.app, events::WIDGET_INSTANCES, &instances);
            crate::panels::emit_to_panels(&self.app, events::WIDGET_INSTANCES, &instances);
            let ids: Vec<String> = instances.iter().map(|i| i.id.clone()).collect();
            crate::panels::retain(&self.app, &ids);
        }
    }

    /// No Dock on screen (full-screen app, Dock off): polling providers pause.
    pub fn set_docks_visible(&self, visible: bool) {
        let mut inner = lock(&self.inner);
        if inner.docks_visible == visible {
            return;
        }
        inner.docks_visible = visible;
        tracing::debug!(visible, "widget providers follow Dock visibility");
        for (id, sup) in &inner.supervisors {
            sup.set_active(visible || !self.pauses(&inner.instances, *id));
        }
    }

    pub fn snapshot(&self) -> WidgetsSnapshot {
        let inner = lock(&self.inner);
        WidgetsSnapshot {
            sdk: WIDGET_SDK_VERSION.into(),
            catalog: self.registry.catalog(),
            instances: inner.instances.clone(),
            data: inner
                .supervisors
                .values()
                .filter_map(Supervisor::latest)
                .collect(),
        }
    }

    /// A widget asks ARC Core to act. Checked against its manifest.
    pub fn command(&self, instance: &str, command: WidgetCommand) -> Result<(), IpcError> {
        let widget = lock(&self.inner)
            .instances
            .iter()
            .find(|i| i.id == instance)
            .map(|i| i.widget.clone())
            .ok_or_else(|| IpcError::new(ErrorCode::InvalidInput, "unknown widget instance"))?;
        let manifest = self
            .registry
            .get(&widget)
            .ok_or_else(|| IpcError::new(ErrorCode::InvalidInput, "unknown widget"))?;
        if let Err(err) = permissions::check(manifest, &permissions::for_command(command)) {
            tracing::warn!(instance, error = %err, "widget command refused");
            return Err(IpcError::new(ErrorCode::InvalidInput, err.to_string()));
        }
        let action = match command {
            WidgetCommand::MediaPlayPause => MediaAction::PlayPause,
            WidgetCommand::MediaNext => MediaAction::Next,
            WidgetCommand::MediaPrevious => MediaAction::Previous,
        };
        let waker = lock(&self.media.waker)
            .clone()
            .ok_or_else(|| IpcError::new(ErrorCode::Internal, "media provider is not running"))?;
        {
            let mut queue = lock(&self.media.actions);
            if queue.len() >= MAX_MEDIA_ACTIONS {
                return Err(IpcError::new(ErrorCode::Internal, "media provider is busy"));
            }
            queue.push_back(action);
        }
        waker.wake();
        Ok(())
    }

    fn sink(&self) -> Sink {
        let app = self.app.clone();
        Arc::new(move |data: WidgetData| {
            dock::emit_to_docks(&app, events::WIDGET_DATA, &data);
            crate::panels::emit_to_panels(&app, events::WIDGET_DATA, &data);
        })
    }

    fn factory(&self, provider: WidgetProviderId) -> ProviderFactory {
        match provider {
            WidgetProviderId::SystemMetrics => Box::new(|| Box::new(system_metrics())),
            WidgetProviderId::Media => {
                let control = Arc::clone(&self.media);
                Box::new(move || {
                    Box::new(MediaProvider {
                        control: Arc::clone(&control),
                    })
                })
            }
        }
    }
}

impl Drop for WidgetsService {
    fn drop(&mut self) {
        for sup in lock(&self.inner).supervisors.values() {
            sup.stop();
        }
    }
}

/// Starts the widget service; call once in `setup`.
pub fn start(app: &AppHandle) {
    let config = app.state::<crate::state::AppState>().config().clone();
    app.manage(WidgetsService::start(app.clone(), &config));
}

/// Re-applies the configured widgets after a configuration change.
pub fn sync(app: &AppHandle) {
    if let Some(service) = app.try_state::<WidgetsService>() {
        let config = app.state::<crate::state::AppState>().config().clone();
        service.sync(&config);
    }
}

/// Follows the Docks: pause polling while none is on screen.
pub fn follow_docks(app: &AppHandle) {
    if let Some(service) = app.try_state::<WidgetsService>() {
        service.set_docks_visible(dock::any_visible(app));
    }
}

fn whole(percent: f32) -> f32 {
    percent.clamp(0.0, 100.0).round()
}

fn megabytes(bytes: u64) -> u32 {
    u32::try_from(bytes / (1024 * 1024)).unwrap_or(u32::MAX)
}

fn system_metrics() -> impl Provider {
    let mut before = metrics::cpu_times().ok();
    let mut gpu = match metrics::GpuCounters::open() {
        Ok(counters) => Some(counters),
        Err(err) => {
            tracing::info!(error = %err, "GPU counters unavailable; System Monitor shows CPU and memory only");
            None
        }
    };
    Polling::new(METRICS_INTERVAL, move || {
        let now = metrics::cpu_times().map_err(ProviderError::new)?;
        let cpu = before
            .and_then(|b| metrics::cpu_percent(b, now))
            .unwrap_or(0.0);
        before = Some(now);
        let memory = metrics::memory().map_err(ProviderError::new)?;
        let gpu_percent = gpu.as_mut().and_then(|g| match g.sample() {
            Ok(value) => value,
            Err(err) => {
                tracing::debug!(error = %err, "GPU sample failed");
                None
            }
        });
        Ok(WidgetPayload::SystemMetrics(SystemMetrics {
            cpu_percent: whole(cpu),
            memory_percent: whole(memory.load_percent as f32),
            memory_used_mb: megabytes(memory.total_bytes.saturating_sub(memory.available_bytes)),
            memory_total_mb: megabytes(memory.total_bytes),
            gpu_percent: gpu_percent.map(whole),
        }))
    })
}

#[derive(Debug)]
struct MediaProvider {
    control: Arc<MediaControl>,
}

fn clip(text: String) -> String {
    if text.chars().count() <= MAX_MEDIA_TEXT {
        text
    } else {
        text.chars().take(MAX_MEDIA_TEXT).collect()
    }
}

fn media_state(info: Option<media::MediaInfo>) -> MediaState {
    MediaState {
        session: info.map(|i| MediaSession {
            title: clip(i.title),
            artist: clip(i.artist),
            source_app: clip(i.source_app),
            source_name: i.source_name.map(clip),
            playback: match i.playback {
                media::Playback::Playing => MediaPlayback::Playing,
                media::Playback::Paused => MediaPlayback::Paused,
                media::Playback::Stopped => MediaPlayback::Stopped,
                media::Playback::Other => MediaPlayback::Other,
            },
            can_play_pause: i.can_play_pause,
            can_next: i.can_next,
            can_previous: i.can_previous,
        }),
    }
}

impl Provider for MediaProvider {
    fn run(&mut self, ctx: &ProviderContext) -> Result<(), ProviderError> {
        let waker = ctx.waker();
        let mut watcher = MediaWatcher::start(move || waker.wake()).map_err(ProviderError::new)?;
        *lock(&self.control.waker) = Some(ctx.waker());
        let result = (|| loop {
            loop {
                let next = lock(&self.control.actions).pop_front();
                let Some(action) = next else { break };
                match watcher.act(action) {
                    Ok(true) => {}
                    Ok(false) => tracing::info!(?action, "media app ignored the action"),
                    Err(err) => tracing::warn!(?action, error = %err, "media action failed"),
                }
            }
            let state = media_state(watcher.read().map_err(ProviderError::new)?);
            if let Err(err) = ctx.publish(WidgetPayload::Media(state)) {
                tracing::debug!(error = %err, "media update dropped");
            }
            if ctx.wait(MEDIA_REFRESH) == Wake::Stop {
                return Ok(());
            }
        })();
        *lock(&self.control.waker) = None;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_text_is_clipped() {
        let long = "я".repeat(MAX_MEDIA_TEXT + 10);
        assert_eq!(clip(long).chars().count(), MAX_MEDIA_TEXT);
        assert_eq!(clip("ok".into()), "ok");
    }

    #[test]
    fn megabytes_round_down() {
        assert_eq!(megabytes(3 * 1024 * 1024 - 1), 2);
    }
}
