//! A dedicated single-threaded-apartment (STA) thread for shell COM work.
//!
//! Shell APIs (icons, display names, ShellExecute) need COM, can be slow, and
//! must not run on the UI thread. One long-lived worker processes jobs in
//! order from a bounded queue (no unbounded growth, ARCHITECTURE §11). A job
//! that panics is logged and the worker keeps running.

use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
};

type Job = Box<dyn FnOnce() + Send + 'static>;

/// Queue capacity. Enough for a full Dock of icon requests at once.
const QUEUE_CAPACITY: usize = 128;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WorkerError {
    #[error("shell worker queue is full")]
    Busy,
    #[error("shell worker has stopped")]
    Stopped,
    #[error("shell worker did not answer within {0:?}")]
    Timeout(Duration),
    #[error("shell worker job panicked")]
    Panicked,
}

#[derive(Debug)]
pub struct ShellWorker {
    sender: SyncSender<Job>,
    thread: Option<JoinHandle<()>>,
}

impl ShellWorker {
    pub fn spawn() -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel::<Job>(QUEUE_CAPACITY);
        let thread = std::thread::Builder::new()
            .name("arc-shell".into())
            .spawn(move || run(receiver))?;
        Ok(Self {
            sender,
            thread: Some(thread),
        })
    }

    /// Queues `job` without waiting for it. Fails fast when the queue is full.
    pub fn submit(&self, job: impl FnOnce() + Send + 'static) -> Result<(), WorkerError> {
        self.sender.try_send(Box::new(job)).map_err(|e| match e {
            TrySendError::Full(_) => WorkerError::Busy,
            TrySendError::Disconnected(_) => WorkerError::Stopped,
        })
    }

    /// Runs `job` on the worker and waits for its result. Must not be called
    /// from the UI thread (it blocks) nor from the worker itself (deadlock).
    pub fn call<R: Send + 'static>(
        &self,
        timeout: Duration,
        job: impl FnOnce() -> R + Send + 'static,
    ) -> Result<R, WorkerError> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.submit(move || {
            let _ = reply.send(job());
        })?;
        answer.recv_timeout(timeout).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => WorkerError::Timeout(timeout),
            // The job dropped `reply` without sending: it panicked.
            mpsc::RecvTimeoutError::Disconnected => WorkerError::Panicked,
        })
    }
}

impl Drop for ShellWorker {
    fn drop(&mut self) {
        // Closing the channel ends the loop; replace the sender to drop it.
        let (closed, _) = mpsc::sync_channel(0);
        self.sender = closed;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(receiver: Receiver<Job>) {
    let _com = ComApartment::enter();
    for job in receiver {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
            tracing::error!("shell worker job panicked; continuing");
        }
    }
}

/// COM initialized as a single-threaded apartment for the current thread,
/// until dropped. Create it at the top of a thread that calls shell APIs.
#[derive(Debug)]
pub struct ComApartment {
    initialized: bool,
    // COM apartments are per thread: the guard must not move to another one.
    _not_send: std::marker::PhantomData<*const ()>,
}

impl ComApartment {
    pub fn enter() -> Self {
        Self::init(COINIT_APARTMENTTHREADED)
    }

    /// COM in the multithreaded apartment: for worker threads that block on
    /// WinRT async operations (radios).
    pub fn enter_mta() -> Self {
        Self::init(COINIT_MULTITHREADED)
    }

    fn init(model: windows::Win32::System::Com::COINIT) -> Self {
        // SAFETY: initializes COM for this thread only; balanced in Drop.
        let result = unsafe { CoInitializeEx(None, model) };
        if result.is_err() {
            tracing::error!(error = ?result, "COM initialization failed");
        }
        Self {
            initialized: result.is_ok(),
            _not_send: std::marker::PhantomData,
        }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: matches the successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_returns_the_job_result() {
        let worker = ShellWorker::spawn().expect("spawn");
        assert_eq!(worker.call(Duration::from_secs(5), || 2 + 2), Ok(4));
    }

    #[test]
    fn a_panicking_job_does_not_stop_the_worker() {
        let worker = ShellWorker::spawn().expect("spawn");
        let result = worker.call(Duration::from_secs(5), || -> u8 { panic!("boom") });
        assert_eq!(result, Err(WorkerError::Panicked));
        assert_eq!(worker.call(Duration::from_secs(5), || 7), Ok(7));
    }

    #[test]
    fn shell_items_resolve_on_the_worker() {
        use crate::shell::{ShellTarget, display_name, icon_png};
        let worker = ShellWorker::spawn().expect("spawn");
        let target = ShellTarget::Path("%WINDIR%\\explorer.exe".into());
        let t = target.clone();
        let name = worker
            .call(Duration::from_secs(10), move || display_name(&t))
            .expect("call");
        assert!(!name.expect("display name").is_empty());
        let png = worker
            .call(Duration::from_secs(10), move || icon_png(&target, 64))
            .expect("call");
        let png = png.expect("icon");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn missing_targets_fail_to_resolve() {
        use crate::shell::{ShellTarget, display_name};
        let worker = ShellWorker::spawn().expect("spawn");
        let target = ShellTarget::Path("C:\\definitely\\not\\here\\arc.exe".into());
        let result = worker.call(Duration::from_secs(10), move || display_name(&target));
        assert!(result.expect("call").is_err());
    }
}
