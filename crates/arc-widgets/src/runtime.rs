//! Widget Runtime: every data provider runs on its own supervised thread.
//!
//! Guarantees (ARCHITECTURE §8.3):
//! - a panic in a provider is caught on its thread ([`panic_is_contained`]
//!   tells ARC's panic hooks not to treat it as an ARC crash);
//! - a failed provider restarts with exponential backoff and is stopped for
//!   the session after [`RestartPolicy::max_attempts`] quick failures;
//! - payloads are size-checked, de-duplicated and rate-limited before they
//!   leave the runtime;
//! - providers pause while no Dock is on screen, when the app says so;
//! - a provider that hangs blocks only its own thread: stopping does not
//!   wait for it.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arc_contracts::{ProviderHealth, WidgetData, WidgetPayload, WidgetProviderId};

/// Largest serialized payload a provider may publish.
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- panic containment ------------------------------------------------------

thread_local! {
    static CONTAINED: Cell<bool> = const { Cell::new(false) };
}

/// True while the current thread runs provider code whose panics the runtime
/// catches. ARC's panic hook uses it to skip crash handling (restoring the
/// Windows taskbar) for a widget's panic.
pub fn panic_is_contained() -> bool {
    CONTAINED.with(Cell::get)
}

fn contained<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    CONTAINED.with(|c| c.set(true));
    let result = catch_unwind(AssertUnwindSafe(f));
    CONTAINED.with(|c| c.set(false));
    result.map_err(|panic| {
        panic
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into())
    })
}

// ---- restart policy -----------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestartPolicy {
    /// Delay before the first restart; doubles with every further failure.
    pub initial: Duration,
    pub max: Duration,
    /// Consecutive quick failures before the provider is given up.
    pub max_attempts: u32,
    /// A provider that ran this long before failing starts counting anew.
    pub healthy_after: Duration,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self {
            initial: Duration::from_millis(500),
            max: Duration::from_secs(30),
            max_attempts: 5,
            healthy_after: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Backoff {
    policy: RestartPolicy,
    attempt: u32,
}

impl Backoff {
    pub fn new(policy: RestartPolicy) -> Self {
        Self { policy, attempt: 0 }
    }

    /// Records a failure after the provider ran for `ran_for`. Returns the
    /// delay before the next start, or `None` to give up.
    pub fn on_failure(&mut self, ran_for: Duration) -> Option<Duration> {
        if ran_for >= self.policy.healthy_after {
            self.attempt = 0;
        }
        self.attempt += 1;
        if self.attempt > self.policy.max_attempts {
            return None;
        }
        let factor = 1u32.checked_shl(self.attempt - 1).unwrap_or(u32::MAX);
        Some(
            self.policy
                .initial
                .saturating_mul(factor)
                .min(self.policy.max),
        )
    }

    pub fn attempt(&self) -> u32 {
        self.attempt
    }
}

// ---- rate limit ------------------------------------------------------------------

/// Token bucket: `burst` messages at once, `per_second` sustained.
#[derive(Debug, Clone)]
pub struct RateLimiter {
    burst: f64,
    per_second: f64,
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    pub fn new(burst: u32, per_second: u32, now: Instant) -> Self {
        Self {
            burst: f64::from(burst),
            per_second: f64::from(per_second),
            tokens: f64::from(burst),
            last: now,
        }
    }

    pub fn allow(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * self.per_second).min(self.burst);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

// ---- providers -------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ProviderError(pub String);

impl ProviderError {
    pub fn new(message: impl std::fmt::Display) -> Self {
        Self(message.to_string())
    }
}

/// A data source. `run` blocks until [`ProviderContext::wait`] reports a stop
/// (return `Ok`) or the provider fails (return `Err` or panic).
pub trait Provider: Send {
    fn run(&mut self, ctx: &ProviderContext) -> Result<(), ProviderError>;
}

/// Creates a fresh provider for every (re)start.
pub type ProviderFactory = Box<dyn FnMut() -> Box<dyn Provider> + Send>;

/// Receives every message of a provider (data or health).
pub type Sink = Arc<dyn Fn(WidgetData) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PublishError {
    #[error("payload of {0} bytes exceeds the 64 KiB limit")]
    TooLarge(usize),
    #[error("provider publishes too often; message dropped")]
    RateLimited,
}

/// Why [`ProviderContext::wait`] returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// [`Waker::wake`] was called (an OS event, or the Dock came back).
    Woken,
    Timeout,
    /// The provider must return.
    Stop,
}

#[derive(Debug)]
struct Control {
    stop: bool,
    active: bool,
    woken: bool,
}

#[derive(Debug)]
struct Shared {
    control: Mutex<Control>,
    cv: Condvar,
}

impl Shared {
    fn wake(&self) {
        lock(&self.control).woken = true;
        self.cv.notify_all();
    }
}

/// Lets OS callbacks (any thread) wake the provider's loop.
#[derive(Debug, Clone)]
pub struct Waker(Arc<Shared>);

impl Waker {
    pub fn wake(&self) {
        self.0.wake();
    }
}

struct Publisher {
    rev: u32,
    health: ProviderHealth,
    last: Option<WidgetPayload>,
    limiter: RateLimiter,
    sink: Sink,
}

impl std::fmt::Debug for Publisher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Publisher")
            .field("rev", &self.rev)
            .field("health", &self.health)
            .finish_non_exhaustive()
    }
}

/// What a provider sees of the runtime.
#[derive(Debug)]
pub struct ProviderContext {
    id: WidgetProviderId,
    shared: Arc<Shared>,
    publisher: Mutex<Publisher>,
}

impl ProviderContext {
    pub fn id(&self) -> WidgetProviderId {
        self.id
    }

    /// Sends `payload` to the widgets. Identical consecutive payloads are
    /// not sent again.
    pub fn publish(&self, payload: WidgetPayload) -> Result<(), PublishError> {
        let size = serde_json::to_vec(&payload).map_or(usize::MAX, |v| v.len());
        if size > MAX_PAYLOAD_BYTES {
            return Err(PublishError::TooLarge(size));
        }
        let mut p = lock(&self.publisher);
        if p.last.as_ref() == Some(&payload) && p.health == ProviderHealth::Running {
            return Ok(());
        }
        if !p.limiter.allow(Instant::now()) {
            return Err(PublishError::RateLimited);
        }
        p.last = Some(payload);
        p.health = ProviderHealth::Running;
        Self::emit(self.id, &mut p);
        Ok(())
    }

    fn set_health(&self, health: ProviderHealth) {
        let mut p = lock(&self.publisher);
        if p.health == health {
            return;
        }
        p.health = health;
        Self::emit(self.id, &mut p);
    }

    fn emit(id: WidgetProviderId, p: &mut Publisher) {
        p.rev = p.rev.wrapping_add(1);
        (p.sink)(WidgetData {
            provider: id,
            rev: p.rev,
            health: p.health.clone(),
            payload: p.last.clone(),
        });
    }

    fn latest(&self) -> Option<WidgetData> {
        let p = lock(&self.publisher);
        (p.rev > 0).then(|| WidgetData {
            provider: self.id,
            rev: p.rev,
            health: p.health.clone(),
            payload: p.last.clone(),
        })
    }

    pub fn stopping(&self) -> bool {
        lock(&self.shared.control).stop
    }

    /// Whether a Dock is on screen (polling providers sample only then).
    pub fn is_active(&self) -> bool {
        lock(&self.shared.control).active
    }

    pub fn waker(&self) -> Waker {
        Waker(Arc::clone(&self.shared))
    }

    /// Sleeps up to `timeout`, or until woken or stopped.
    pub fn wait(&self, timeout: Duration) -> Wake {
        let deadline = Instant::now() + timeout;
        let mut c = lock(&self.shared.control);
        loop {
            if c.stop {
                return Wake::Stop;
            }
            if c.woken {
                c.woken = false;
                return Wake::Woken;
            }
            let now = Instant::now();
            if now >= deadline {
                return Wake::Timeout;
            }
            c = self
                .shared
                .cv
                .wait_timeout(c, deadline - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// Blocks while paused. Returns false when the provider must stop.
    pub fn wait_while_paused(&self) -> bool {
        let mut c = lock(&self.shared.control);
        while !c.active && !c.stop {
            c = self
                .shared
                .cv
                .wait(c)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        !c.stop
    }

    /// Sleeps `delay` unless stopped first. Returns false on stop.
    fn sleep(&self, delay: Duration) -> bool {
        let deadline = Instant::now() + delay;
        let mut c = lock(&self.shared.control);
        loop {
            if c.stop {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            c = self
                .shared
                .cv
                .wait_timeout(c, deadline - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

/// Samples every `interval` while active: for data Windows only offers by
/// polling (ARCHITECTURE §5.2).
pub struct Polling<F> {
    interval: Duration,
    sample: F,
}

impl<F> Polling<F>
where
    F: FnMut() -> Result<WidgetPayload, ProviderError> + Send,
{
    pub fn new(interval: Duration, sample: F) -> Self {
        Self { interval, sample }
    }
}

impl<F> std::fmt::Debug for Polling<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Polling")
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

impl<F> Provider for Polling<F>
where
    F: FnMut() -> Result<WidgetPayload, ProviderError> + Send,
{
    fn run(&mut self, ctx: &ProviderContext) -> Result<(), ProviderError> {
        loop {
            if !ctx.wait_while_paused() {
                return Ok(());
            }
            let payload = (self.sample)()?;
            if let Err(err) = ctx.publish(payload) {
                tracing::warn!(provider = ?ctx.id(), error = %err, "widget data dropped");
            }
            if ctx.wait(self.interval) == Wake::Stop {
                return Ok(());
            }
        }
    }
}

// ---- supervisor ------------------------------------------------------------------

/// Owns one provider thread.
#[derive(Debug)]
pub struct Supervisor {
    ctx: Arc<ProviderContext>,
    thread: Option<JoinHandle<()>>,
}

impl Supervisor {
    pub fn spawn(
        id: WidgetProviderId,
        mut factory: ProviderFactory,
        policy: RestartPolicy,
        sink: Sink,
        active: bool,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            control: Mutex::new(Control {
                stop: false,
                active,
                woken: false,
            }),
            cv: Condvar::new(),
        });
        let ctx = Arc::new(ProviderContext {
            id,
            shared,
            publisher: Mutex::new(Publisher {
                rev: 0,
                health: if active {
                    ProviderHealth::Running
                } else {
                    ProviderHealth::Paused
                },
                last: None,
                limiter: RateLimiter::new(20, 10, Instant::now()),
                sink,
            }),
        });
        let thread_ctx = Arc::clone(&ctx);
        let thread = std::thread::Builder::new()
            .name(format!("arc-widget-{id:?}"))
            .spawn(move || supervise(&thread_ctx, &mut factory, policy))?;
        Ok(Self {
            ctx,
            thread: Some(thread),
        })
    }

    pub fn id(&self) -> WidgetProviderId {
        self.ctx.id
    }

    /// Pauses (`false`) or resumes the provider; resuming wakes it at once.
    pub fn set_active(&self, active: bool) {
        {
            let mut c = lock(&self.ctx.shared.control);
            if c.active == active {
                return;
            }
            c.active = active;
            c.woken = active;
        }
        self.ctx.shared.cv.notify_all();
        let failed = matches!(
            lock(&self.ctx.publisher).health,
            ProviderHealth::Failed { .. }
        );
        if !failed {
            self.ctx.set_health(if active {
                ProviderHealth::Running
            } else {
                ProviderHealth::Paused
            });
        }
    }

    /// The last message, for snapshots; `None` before the first one.
    pub fn latest(&self) -> Option<WidgetData> {
        self.ctx.latest()
    }

    /// Asks the provider to stop. Does not wait: a hung provider must not
    /// hang ARC. Its thread ends when the provider returns.
    pub fn stop(&self) {
        lock(&self.ctx.shared.control).stop = true;
        self.ctx.shared.cv.notify_all();
    }

    /// Stops and waits for the thread (tests and orderly shutdown).
    pub fn join(mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn supervise(ctx: &ProviderContext, factory: &mut ProviderFactory, policy: RestartPolicy) {
    let mut backoff = Backoff::new(policy);
    loop {
        if ctx.stopping() {
            return;
        }
        let started = Instant::now();
        let reason = match contained(|| factory().run(ctx)) {
            Ok(Ok(())) if ctx.stopping() => return,
            Ok(Ok(())) => "provider returned without being stopped".to_owned(),
            Ok(Err(err)) => err.0,
            Err(panic) => format!("panic: {panic}"),
        };
        if ctx.stopping() {
            return;
        }
        match backoff.on_failure(started.elapsed()) {
            Some(delay) => {
                tracing::warn!(provider = ?ctx.id, %reason, attempt = backoff.attempt(), ?delay, "widget data provider failed, restarting");
                ctx.set_health(ProviderHealth::Restarting {
                    attempt: backoff.attempt(),
                    retry_in_ms: u32::try_from(delay.as_millis()).unwrap_or(u32::MAX),
                });
                if !ctx.sleep(delay) {
                    return;
                }
            }
            None => {
                tracing::error!(provider = ?ctx.id, %reason, "widget data provider failed too often, stopped for this session");
                ctx.set_health(ProviderHealth::Failed { reason });
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_contracts::{MediaState, SystemMetrics};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn metrics(cpu: f32) -> WidgetPayload {
        WidgetPayload::SystemMetrics(SystemMetrics {
            cpu_percent: cpu,
            memory_percent: 50.0,
            memory_used_mb: 8000,
            memory_total_mb: 16000,
            gpu_percent: None,
        })
    }

    fn fast_policy() -> RestartPolicy {
        RestartPolicy {
            initial: Duration::from_millis(5),
            max: Duration::from_millis(20),
            max_attempts: 3,
            healthy_after: Duration::from_secs(60),
        }
    }

    type Log = Arc<Mutex<Vec<WidgetData>>>;

    fn collector() -> (Sink, Log) {
        let log: Log = Arc::default();
        let sink_log = Arc::clone(&log);
        (Arc::new(move |d| lock(&sink_log).push(d)), log)
    }

    /// Waits until `pred` holds for the collected messages (2 s at most).
    fn wait_for(log: &Log, pred: impl Fn(&[WidgetData]) -> bool) -> Vec<WidgetData> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let snapshot = lock(log).clone();
            if pred(&snapshot) || Instant::now() > deadline {
                return snapshot;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn backoff_doubles_then_gives_up() {
        let mut b = Backoff::new(RestartPolicy::default());
        let quick = Duration::from_millis(10);
        let delays: Vec<_> = (0..6).map(|_| b.on_failure(quick)).collect();
        assert_eq!(
            delays,
            [
                Some(Duration::from_millis(500)),
                Some(Duration::from_secs(1)),
                Some(Duration::from_secs(2)),
                Some(Duration::from_secs(4)),
                Some(Duration::from_secs(8)),
                None
            ]
        );
    }

    #[test]
    fn backoff_is_capped_and_resets_after_a_healthy_run() {
        let policy = RestartPolicy {
            max_attempts: 10,
            ..RestartPolicy::default()
        };
        let mut b = Backoff::new(policy);
        let quick = Duration::from_millis(1);
        for _ in 0..8 {
            b.on_failure(quick);
        }
        assert_eq!(b.on_failure(quick), Some(Duration::from_secs(30)));
        assert_eq!(
            b.on_failure(Duration::from_secs(61)),
            Some(Duration::from_millis(500))
        );
        assert_eq!(b.attempt(), 1);
    }

    #[test]
    fn rate_limiter_allows_bursts_then_refills() {
        let t0 = Instant::now();
        let mut r = RateLimiter::new(3, 2, t0);
        assert!(r.allow(t0) && r.allow(t0) && r.allow(t0));
        assert!(!r.allow(t0));
        assert!(r.allow(t0 + Duration::from_millis(500)));
        assert!(!r.allow(t0 + Duration::from_millis(500)));
    }

    struct Panics(Arc<AtomicU32>, Arc<Mutex<Vec<bool>>>);
    impl Provider for Panics {
        fn run(&mut self, _ctx: &ProviderContext) -> Result<(), ProviderError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            lock(&self.1).push(panic_is_contained());
            panic!("widget bug");
        }
    }

    #[test]
    fn panicking_provider_is_contained_restarted_and_given_up() {
        let starts = Arc::new(AtomicU32::new(0));
        let flags: Arc<Mutex<Vec<bool>>> = Arc::default();
        let (sink, log) = collector();
        let (s, f) = (Arc::clone(&starts), Arc::clone(&flags));
        let sup = Supervisor::spawn(
            WidgetProviderId::Media,
            Box::new(move || Box::new(Panics(Arc::clone(&s), Arc::clone(&f)))),
            fast_policy(),
            sink,
            true,
        )
        .expect("spawn");
        let msgs = wait_for(&log, |m| {
            m.iter()
                .any(|d| matches!(d.health, ProviderHealth::Failed { .. }))
        });
        sup.join();
        assert_eq!(starts.load(Ordering::SeqCst), 4, "first start + 3 restarts");
        assert!(lock(&flags).iter().all(|f| *f), "panics ran contained");
        assert!(
            !panic_is_contained(),
            "the flag never leaks to other threads"
        );
        let restarts: Vec<u32> = msgs
            .iter()
            .filter_map(|d| match d.health {
                ProviderHealth::Restarting { attempt, .. } => Some(attempt),
                _ => None,
            })
            .collect();
        assert_eq!(restarts, [1, 2, 3]);
        match &msgs.last().expect("messages").health {
            ProviderHealth::Failed { reason } => assert!(reason.contains("widget bug")),
            other => panic!("unexpected {other:?}"),
        }
        let revs: Vec<u32> = msgs.iter().map(|d| d.rev).collect();
        assert!(revs.windows(2).all(|w| w[1] == w[0] + 1), "{revs:?}");
    }

    #[test]
    fn erroring_provider_restarts_and_recovers() {
        let starts = Arc::new(AtomicU32::new(0));
        let (sink, log) = collector();
        let s = Arc::clone(&starts);
        let sup = Supervisor::spawn(
            WidgetProviderId::SystemMetrics,
            Box::new(move || {
                let n = s.fetch_add(1, Ordering::SeqCst);
                Box::new(Polling::new(Duration::from_millis(1), move || {
                    if n == 0 {
                        Err(ProviderError::new("PDH unavailable"))
                    } else {
                        Ok(metrics(10.0))
                    }
                }))
            }),
            fast_policy(),
            sink,
            true,
        )
        .expect("spawn");
        let msgs = wait_for(&log, |m| m.iter().any(|d| d.payload.is_some()));
        sup.join();
        assert!(matches!(
            msgs[0].health,
            ProviderHealth::Restarting { attempt: 1, .. }
        ));
        let data = msgs.iter().find(|d| d.payload.is_some()).expect("data");
        assert_eq!(data.health, ProviderHealth::Running);
        assert_eq!(data.payload, Some(metrics(10.0)));
        assert_eq!(
            lock(&log).iter().filter(|d| d.payload.is_some()).count(),
            1,
            "identical samples are sent once"
        );
    }

    struct Publishes(WidgetPayload, Arc<Mutex<Option<Result<(), PublishError>>>>);
    impl Provider for Publishes {
        fn run(&mut self, ctx: &ProviderContext) -> Result<(), ProviderError> {
            *lock(&self.1) = Some(ctx.publish(self.0.clone()));
            while ctx.wait(Duration::from_secs(5)) != Wake::Stop {}
            Ok(())
        }
    }

    #[test]
    fn oversized_payload_is_refused() {
        let huge = WidgetPayload::Media(MediaState {
            session: Some(arc_contracts::MediaSession {
                title: "x".repeat(MAX_PAYLOAD_BYTES),
                artist: String::new(),
                source_app: "app".into(),
                source_name: None,
                playback: arc_contracts::MediaPlayback::Playing,
                can_play_pause: true,
                can_next: false,
                can_previous: false,
            }),
        });
        let result: Arc<Mutex<Option<Result<(), PublishError>>>> = Arc::default();
        let (sink, log) = collector();
        let r = Arc::clone(&result);
        let sup = Supervisor::spawn(
            WidgetProviderId::Media,
            Box::new(move || Box::new(Publishes(huge.clone(), Arc::clone(&r)))),
            fast_policy(),
            sink,
            true,
        )
        .expect("spawn");
        let deadline = Instant::now() + Duration::from_secs(2);
        while lock(&result).is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        sup.join();
        assert!(matches!(
            *lock(&result),
            Some(Err(PublishError::TooLarge(_)))
        ));
        assert!(lock(&log).is_empty(), "nothing reached the widgets");
    }

    #[test]
    fn polling_pauses_while_inactive_and_resumes_at_once() {
        let samples = Arc::new(AtomicU32::new(0));
        let (sink, log) = collector();
        let s = Arc::clone(&samples);
        let sup = Supervisor::spawn(
            WidgetProviderId::SystemMetrics,
            Box::new(move || {
                let s = Arc::clone(&s);
                Box::new(Polling::new(Duration::from_secs(60), move || {
                    let n = s.fetch_add(1, Ordering::SeqCst);
                    Ok(metrics(n as f32))
                }))
            }),
            fast_policy(),
            sink,
            false,
        )
        .expect("spawn");
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(
            samples.load(Ordering::SeqCst),
            0,
            "no sampling while paused"
        );
        sup.set_active(true);
        let msgs = wait_for(&log, |m| m.iter().any(|d| d.payload.is_some()));
        assert!(msgs.iter().any(|d| d.payload.is_some()));
        sup.set_active(false);
        let msgs = wait_for(&log, |m| {
            m.last().is_some_and(|d| d.health == ProviderHealth::Paused)
        });
        assert_eq!(
            msgs.last().map(|d| d.health.clone()),
            Some(ProviderHealth::Paused)
        );
        assert!(
            msgs.last().and_then(|d| d.payload.clone()).is_some(),
            "last data is kept"
        );
        sup.set_active(true);
        wait_for(&log, |_| samples.load(Ordering::SeqCst) >= 2);
        assert!(
            samples.load(Ordering::SeqCst) >= 2,
            "resume samples at once, not after 60 s"
        );
        sup.join();
    }

    struct Hangs;
    impl Provider for Hangs {
        fn run(&mut self, _ctx: &ProviderContext) -> Result<(), ProviderError> {
            std::thread::sleep(Duration::from_secs(3600));
            Ok(())
        }
    }

    #[test]
    fn stopping_a_hung_provider_does_not_block() {
        let (sink, _log) = collector();
        let sup = Supervisor::spawn(
            WidgetProviderId::Media,
            Box::new(|| Box::new(Hangs)),
            fast_policy(),
            sink,
            true,
        )
        .expect("spawn");
        let t = Instant::now();
        drop(sup);
        assert!(t.elapsed() < Duration::from_millis(100));
    }
}
