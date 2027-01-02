//! Shared FFmpeg preview transcodes.
//!
//! A job is identified by its cache key (`<direction><size>/<hash>`). The first
//! request starts FFmpeg and every request for the same key attaches to the
//! same in-memory buffer while the encoder runs. The job lives in its own Tokio
//! task, so closing a viewer connection neither stops FFmpeg nor throws the
//! result away: the clip is still written to the cache for later requests.
//!
//! Transcodes are the lowest-priority preview class in
//! [`PreviewScheduler`](super::PreviewScheduler): queued jobs wait for image
//! renders and frame extractions and start only when a transcode slot is free.
//! The scheduler's adaptive per-class limit replaces the old fixed semaphore.
//! Jobs beyond the budget wait without spawning FFmpeg; if all viewers of a
//! still-queued job disappear, it is cancelled. A transcode that has already
//! started is never interrupted (variant A) and still fills the cache.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};

use axum::body::Bytes;
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Child;
use tokio::sync::{Notify, watch};
use tokio_stream::Stream;

use super::scheduler::{PreviewClass, PreviewOrigin, PreviewScheduler};

/// Legacy cap kept for diagnostics/tests. The effective limit comes from
/// [`PreviewScheduler`] (adaptive, overridable via `[preview.scheduler]`).
pub const MAX_CONCURRENT_TRANSCODES: usize = 2;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Deduplicates concurrent transcodes and schedules them at low priority.
#[derive(Clone)]
pub struct TranscodeHub {
    in_flight: Arc<Mutex<HashMap<String, Arc<ActiveTranscode>>>>,
    scheduler: PreviewScheduler,
    running: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

struct ActiveTranscode {
    state: Mutex<TranscodeState>,
    /// Publishes [`TranscodeState::version`] so waiting streams wake up.
    notify: watch::Sender<u64>,
    /// Number of live [`HubTranscodeStream`] subscribers.
    subscribers: AtomicUsize,
    /// Wakes a queued job when its last subscriber disappears.
    cancel: Notify,
}

struct TranscodeState {
    /// Every byte produced so far. Late subscribers replay it from the start.
    buffer: Vec<u8>,
    status: TranscodeStatus,
    /// Incremented under the state lock on every buffer or status change.
    version: u64,
    /// Once FFmpeg starts, viewer loss no longer cancels the job.
    started: bool,
    /// Set while the job is still queued and all viewers went away.
    cancelled: bool,
}

#[derive(Clone)]
enum TranscodeStatus {
    Running,
    Finished,
    Failed(String),
}

impl ActiveTranscode {
    fn new() -> Self {
        Self {
            state: Mutex::new(TranscodeState {
                buffer: Vec::new(),
                status: TranscodeStatus::Running,
                version: 0,
                started: false,
                cancelled: false,
            }),
            notify: watch::channel(0).0,
            subscribers: AtomicUsize::new(0),
            cancel: Notify::new(),
        }
    }

    fn add_subscriber(&self) {
        self.subscribers.fetch_add(1, Ordering::SeqCst);
    }

    fn remove_subscriber(&self) {
        let previous = self.subscribers.fetch_sub(1, Ordering::SeqCst);
        if previous == 1 {
            self.cancel_if_queued();
        }
    }

    fn is_cancelled(&self) -> bool {
        self.lock().cancelled
    }

    /// Marks a still-queued job cancelled and wakes its scheduler wait.
    fn cancel_if_queued(&self) {
        let version = {
            let mut state = self.lock();
            if state.started || state.cancelled || !matches!(state.status, TranscodeStatus::Running)
            {
                return;
            }
            state.cancelled = true;
            state.status = TranscodeStatus::Failed("preview request cancelled".into());
            state.version += 1;
            state.version
        };
        self.publish(version);
        self.cancel.notify_one();
    }

    /// Transitions a granted job to "started" unless it was cancelled while
    /// queued.
    fn try_start(&self) -> bool {
        let mut state = self.lock();
        if state.cancelled {
            return false;
        }
        state.started = true;
        true
    }

    fn lock(&self) -> MutexGuard<'_, TranscodeState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn publish(&self, version: u64) {
        // `send_replace` also updates the value when nobody is subscribed yet;
        // `send` would drop the update and leave late subscribers waiting.
        self.notify.send_replace(version);
    }

    fn append(&self, bytes: &[u8]) {
        let version = {
            let mut state = self.lock();
            state.buffer.extend_from_slice(bytes);
            state.version += 1;
            state.version
        };
        self.publish(version);
    }

    /// Copies an already cached clip to every subscriber of a queued job.
    fn finish_with(&self, buffer: Vec<u8>) {
        let version = {
            let mut state = self.lock();
            state.buffer = buffer;
            state.status = TranscodeStatus::Finished;
            state.version += 1;
            state.version
        };
        self.publish(version);
    }

    fn finish(&self) {
        let version = {
            let mut state = self.lock();
            state.status = TranscodeStatus::Finished;
            state.version += 1;
            state.version
        };
        self.publish(version);
    }

    fn fail(&self, message: String) {
        let version = {
            let mut state = self.lock();
            state.status = TranscodeStatus::Failed(message);
            state.version += 1;
            state.version
        };
        self.publish(version);
    }
}

/// Removes the in-flight entry when the job task ends, whatever the outcome.
struct InFlightGuard {
    in_flight: Arc<Mutex<HashMap<String, Arc<ActiveTranscode>>>>,
    key: String,
    job: Arc<ActiveTranscode>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut map = self
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if map
            .get(&self.key)
            .is_some_and(|current| Arc::ptr_eq(current, &self.job))
        {
            map.remove(&self.key);
        }
    }
}

/// Counts a job as running between getting a permit and its task ending.
struct RunningGuard {
    running: Arc<AtomicUsize>,
}

impl RunningGuard {
    fn enter(running: Arc<AtomicUsize>, peak: Arc<AtomicUsize>) -> Self {
        let active = running.fetch_add(1, Ordering::SeqCst) + 1;
        peak.fetch_max(active, Ordering::SeqCst);
        Self { running }
    }
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.running.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Default for TranscodeHub {
    fn default() -> Self {
        Self::new(PreviewScheduler::default())
    }
}

impl TranscodeHub {
    pub fn new(scheduler: PreviewScheduler) -> Self {
        Self {
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            scheduler,
            running: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn scheduler(&self) -> &PreviewScheduler {
        &self.scheduler
    }

    /// Number of FFmpeg jobs running right now.
    pub fn running(&self) -> usize {
        self.running.load(Ordering::SeqCst)
    }

    /// Highest number of simultaneous FFmpeg jobs observed by this hub.
    pub fn peak_concurrency(&self) -> usize {
        self.peak.load(Ordering::SeqCst)
    }

    /// Attaches to the job for `key`, starting it in the background if needed.
    ///
    /// The returned stream replays every byte produced for the job, including
    /// bytes written before the caller subscribed. `spawn_fn` is only called
    /// once a concurrency permit is available, so queued requests do not start
    /// extra encoder processes.
    pub fn subscribe<F>(
        &self,
        key: String,
        cache_dir: PathBuf,
        final_path: PathBuf,
        spawn_fn: F,
    ) -> HubTranscodeStream
    where
        F: FnOnce() -> Result<Child, String> + Send + 'static,
    {
        self.subscribe_with_origin(key, cache_dir, final_path, PreviewOrigin::Rest, spawn_fn)
    }

    pub fn subscribe_with_origin<F>(
        &self,
        key: String,
        cache_dir: PathBuf,
        final_path: PathBuf,
        origin: PreviewOrigin,
        spawn_fn: F,
    ) -> HubTranscodeStream
    where
        F: FnOnce() -> Result<Child, String> + Send + 'static,
    {
        let mut spawn_job = false;
        let job = {
            let mut map = self
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());

            if let Some(existing) = map.get(&key)
                && !existing.is_cancelled()
            {
                existing.add_subscriber();
                Arc::clone(existing)
            } else {
                let job = Arc::new(ActiveTranscode::new());
                job.add_subscriber();
                // A cancelled job may still be waiting for its slot; replacing
                // the map entry lets a new request start independently. Its
                // old InFlightGuard compares pointers before removing.
                map.insert(key.clone(), Arc::clone(&job));
                spawn_job = true;
                job
            }
        };

        if spawn_job {
            let guard = InFlightGuard {
                in_flight: Arc::clone(&self.in_flight),
                key,
                job: Arc::clone(&job),
            };
            let job_background = Arc::clone(&job);
            let scheduler = self.scheduler.clone();
            let running = Arc::clone(&self.running);
            let peak = Arc::clone(&self.peak);

            tokio::spawn(async move {
                // The guard lives in the task: a dropped HTTP response only
                // drops its stream, never an already-running encoder.
                let _guard = guard;
                run_transcode_job(
                    job_background,
                    scheduler,
                    origin,
                    running,
                    peak,
                    cache_dir,
                    final_path,
                    spawn_fn,
                )
                .await;
            });
        }

        HubTranscodeStream {
            job,
            offset: 0,
            wait_fut: None,
            tracked: true,
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_transcode_job<F>(
    job: Arc<ActiveTranscode>,
    scheduler: PreviewScheduler,
    origin: PreviewOrigin,
    running: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    cache_dir: PathBuf,
    final_path: PathBuf,
    spawn_fn: F,
) where
    F: FnOnce() -> Result<Child, String>,
{
    if job.is_cancelled() {
        job.fail("preview request cancelled".into());
        return;
    }

    let cancel = job.cancel.notified();
    tokio::pin!(cancel);
    let _permit = tokio::select! {
        permit = scheduler.acquire_with_origin(PreviewClass::Transcode, origin) => permit,
        _ = &mut cancel => {
            job.fail("preview request cancelled".into());
            return;
        }
    };

    // A cancellation can race with permit grant; never start FFmpeg in that
    // case.
    if !job.try_start() {
        drop(_permit);
        job.fail("preview request cancelled".into());
        return;
    }

    let _running = RunningGuard::enter(running, peak);

    // While this job was queued another request may have produced the clip.
    if let Ok(existing) = fs::read(&final_path).await
        && !existing.is_empty()
    {
        return job.finish_with(existing);
    }

    if let Err(err) = fs::create_dir_all(&cache_dir).await {
        return job.fail(format!("cannot create transcode cache dir: {err}"));
    }

    let tmp_path = cache_dir.join(format!(
        ".transc.{}.{}.tmp",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut tmp_file = match File::create(&tmp_path).await {
        Ok(file) => file,
        Err(err) => return job.fail(format!("cannot create temp file: {err}")),
    };

    let mut child = match spawn_fn() {
        Ok(child) => child,
        Err(err) => {
            drop(tmp_file);
            let _ = fs::remove_file(&tmp_path).await;
            return job.fail(err);
        }
    };

    let mut stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            let _ = child.kill().await;
            drop(tmp_file);
            let _ = fs::remove_file(&tmp_path).await;
            return job.fail("ffmpeg produced no output pipe".into());
        }
    };

    if let Some(mut stderr) = child.stderr.take() {
        tokio::spawn(async move {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text).await;
            let text = text.trim();
            if !text.is_empty() {
                tracing::warn!("transcode: {text}");
            }
        });
    }

    let mut chunk = vec![0_u8; 64 * 1024];
    loop {
        let read = match stdout.read(&mut chunk).await {
            Ok(0) => break,
            Ok(read) => read,
            Err(err) => {
                let _ = child.kill().await;
                drop(tmp_file);
                let _ = fs::remove_file(&tmp_path).await;
                return job.fail(format!("cannot read ffmpeg output: {err}"));
            }
        };

        // Publish before writing to disk so viewers see frames while FFmpeg is
        // still producing them; the cache write must not delay the stream.
        job.append(&chunk[..read]);

        if let Err(err) = tmp_file.write_all(&chunk[..read]).await {
            let _ = child.kill().await;
            drop(tmp_file);
            let _ = fs::remove_file(&tmp_path).await;
            return job.fail(format!("cannot write transcode cache: {err}"));
        }
    }

    let status = child.wait().await;
    if !matches!(&status, Ok(status) if status.success()) {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path).await;
        let reason = match status {
            Ok(status) => format!("ffmpeg exited with {status}"),
            Err(err) => format!("cannot wait for ffmpeg: {err}"),
        };
        return job.fail(reason);
    }

    if let Err(err) = tmp_file.flush().await {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path).await;
        return job.fail(format!("cannot flush transcode cache: {err}"));
    }
    drop(tmp_file);

    // An atomic rename means readers never observe a half-written clip.
    if let Err(err) = fs::rename(&tmp_path, &final_path).await {
        // Every byte is already in the buffer, so a cache failure must not turn
        // a playable clip into an error for current viewers.
        tracing::error!("transcode: cannot cache {}: {err}", final_path.display());
        let _ = fs::remove_file(&tmp_path).await;
    }

    job.finish();
}

/// Pending notification that the shared job has produced more data.
type WaitFuture = Pin<Box<dyn Future<Output = Result<(), watch::error::RecvError>> + Send>>;

/// Byte stream for one HTTP client, replaying a shared job from `offset`.
pub struct HubTranscodeStream {
    job: Arc<ActiveTranscode>,
    offset: usize,
    wait_fut: Option<WaitFuture>,
    /// Production streams own a subscriber count; unit tests constructing the
    /// struct directly leave this `false`.
    tracked: bool,
}

impl Drop for HubTranscodeStream {
    fn drop(&mut self) {
        if self.tracked {
            self.job.remove_subscriber();
        }
    }
}

enum Action {
    /// New bytes and the buffer length after them.
    Data(Bytes, usize),
    Wait,
    Done,
    Failed(String),
}

impl Stream for HubTranscodeStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            let (action, version) = {
                let state = self.job.lock();
                let action = if self.offset < state.buffer.len() {
                    Action::Data(
                        Bytes::copy_from_slice(&state.buffer[self.offset..]),
                        state.buffer.len(),
                    )
                } else {
                    match &state.status {
                        TranscodeStatus::Running => Action::Wait,
                        TranscodeStatus::Finished => Action::Done,
                        TranscodeStatus::Failed(message) => Action::Failed(message.clone()),
                    }
                };
                (action, state.version)
            };

            match action {
                Action::Data(bytes, length) => {
                    self.offset = length;
                    self.wait_fut = None;
                    return Poll::Ready(Some(Ok(bytes)));
                }
                Action::Done => return Poll::Ready(None),
                Action::Failed(message) => {
                    return Poll::Ready(Some(Err(std::io::Error::other(message))));
                }
                Action::Wait => {
                    if self.wait_fut.is_none() {
                        let mut rx = self.job.notify.subscribe();
                        if *rx.borrow_and_update() != version {
                            // A chunk or a status change landed between the
                            // snapshot and subscribing: read again instead of
                            // waiting for a notification that already happened.
                            continue;
                        }
                        self.wait_fut =
                            Some(Box::pin(async move { rx.changed().await.map(|_| ()) }));
                    }

                    match self.wait_fut.as_mut().unwrap().as_mut().poll(cx) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Ok(())) => self.wait_fut = None,
                        // The sender cannot disappear while this stream holds an
                        // `Arc` to the job; treat it as the end of the clip.
                        Poll::Ready(Err(_)) => return Poll::Ready(None),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio_stream::StreamExt;

    use super::*;

    #[tokio::test]
    async fn stream_replays_bytes_written_before_subscribing() {
        let job = Arc::new(ActiveTranscode::new());
        job.append(b"first");
        let mut stream = HubTranscodeStream {
            job: Arc::clone(&job),
            offset: 0,
            wait_fut: None,
            tracked: false,
        };

        let chunk = stream.next().await.unwrap().unwrap();
        assert_eq!(&*chunk, b"first");

        job.append(b"second");
        job.finish();

        let chunk = stream.next().await.unwrap().unwrap();
        assert_eq!(&*chunk, b"second");
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn stream_wakes_up_when_a_waiting_job_produces_data() {
        let job = Arc::new(ActiveTranscode::new());
        let mut stream = HubTranscodeStream {
            job: Arc::clone(&job),
            offset: 0,
            wait_fut: None,
            tracked: false,
        };

        let producer = tokio::spawn({
            let job = Arc::clone(&job);
            async move {
                tokio::task::yield_now().await;
                job.append(b"late");
                job.finish();
            }
        });

        let chunk = stream.next().await.unwrap().unwrap();
        assert_eq!(&*chunk, b"late");
        assert!(stream.next().await.is_none());
        producer.await.unwrap();
    }

    #[tokio::test]
    async fn finished_empty_job_ends_the_stream() {
        let job = Arc::new(ActiveTranscode::new());
        job.finish();
        let mut stream = HubTranscodeStream {
            job,
            offset: 0,
            wait_fut: None,
            tracked: false,
        };

        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn failed_job_surfaces_its_message() {
        let job = Arc::new(ActiveTranscode::new());
        job.fail("ffmpeg exploded".into());
        let mut stream = HubTranscodeStream {
            job,
            offset: 0,
            wait_fut: None,
            tracked: false,
        };

        let error = stream.next().await.unwrap().unwrap_err();
        assert_eq!(error.to_string(), "ffmpeg exploded");
    }
}
