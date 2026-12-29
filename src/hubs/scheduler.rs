//! Priority scheduler for CPU-heavy preview work.
//!
//! API handlers never enter this queue. Preview jobs are split into three
//! classes, highest priority first:
//!
//! 1. [`PreviewClass::Image`] — libvips renders of still images/covers;
//! 2. [`PreviewClass::VideoFrame`] — FFmpeg extraction of one video frame;
//! 3. [`PreviewClass::Transcode`] — FFmpeg video preview transcodes.
//!
//! The scheduler enforces strict priority between classes and FIFO within a
//! class. A higher-priority job may start while a lower-priority job is still
//! running (it is never killed or paused); the OS priorities of the worker
//! thread/processes ensure the higher-priority work gets CPU first. This also
//! keeps a one-core server responsive without pretending a core can be
//! reserved.
//!
//! Admission counts only active tasks of the same or higher classes against
//! the budget: lower-priority work never delays a higher-priority task.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::oneshot;

use crate::config::PreviewSchedulerConfig;

/// Logical preview priority classes. The discriminant is the priority index
/// (smaller is more important).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
#[repr(usize)]
pub enum PreviewClass {
    Image = 0,
    VideoFrame = 1,
    Transcode = 2,
}

impl PreviewClass {
    pub const ALL: [Self; 3] = [Self::Image, Self::VideoFrame, Self::Transcode];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::VideoFrame => "video_frame",
            Self::Transcode => "transcode",
        }
    }
}

/// Transport priority tier for preview work.
///
/// Local IPC requests (the desktop app running on this machine) always outrank
/// REST requests in the scheduler, including a local transcode over a remote
/// image thumbnail. Within each tier the [`PreviewClass`] order still applies.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
#[repr(usize)]
pub enum PreviewOrigin {
    Local = 0,
    Rest = 1,
}

impl PreviewOrigin {
    pub const fn offset(self) -> usize {
        match self {
            Self::Local => 0,
            Self::Rest => 3,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Rest => "rest",
        }
    }
}

/// Combined class + transport priority.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct PreviewPriority {
    pub class: PreviewClass,
    pub origin: PreviewOrigin,
}

impl PreviewPriority {
    pub const fn new(class: PreviewClass, origin: PreviewOrigin) -> Self {
        Self { class, origin }
    }

    /// 0..2 are local classes, 3..5 are REST classes.
    pub const fn lane(self) -> usize {
        self.origin.offset() + self.class.index()
    }
}

/// Effective concurrency limits in logical cores/tasks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedulerLimits {
    /// Preview budget for jobs of the same or higher priority. Lower-priority
    /// jobs already running do not consume this budget for a higher class.
    pub budget: usize,
    /// Per-class limits for `[Image, VideoFrame, Transcode]`.
    pub caps: [usize; 3],
}

impl SchedulerLimits {
    /// Adaptive defaults based on the number of logical CPUs.
    pub fn auto() -> Self {
        Self::from_cores(available_cores())
    }

    pub fn from_cores(cores: usize) -> Self {
        let cores = cores.max(1);
        // Leave CPU headroom for API/HTTP work. On one core there is no whole
        // core to reserve, so the budget is still one and OS priorities do the
        // actual separation between API and preview workers.
        let budget = if cores >= 8 {
            cores - 2
        } else if cores > 1 {
            cores - 1
        } else {
            1
        }
        .max(1);
        let image_cap = budget;
        let frame_cap = if cores >= 3 { 2 } else { 1 };
        let transcode_cap = if cores >= 5 { 2 } else { 1 };
        Self {
            budget,
            caps: [image_cap, frame_cap, transcode_cap],
        }
    }

    /// Resolves `[preview.scheduler]` overrides on top of the adaptive
    /// defaults. Zero entries are rejected by config loading; `max(1)` here is
    /// a defensive fallback for hand-built test configs.
    pub fn from_config(config: &PreviewSchedulerConfig) -> Self {
        let auto = Self::auto();
        let budget = config
            .max_jobs
            .map(|value| value as usize)
            .unwrap_or(auto.budget)
            .max(1);
        let caps = [
            config
                .image_jobs
                .map(|value| value as usize)
                .unwrap_or(auto.caps[0])
                .max(1),
            config
                .frame_jobs
                .map(|value| value as usize)
                .unwrap_or(auto.caps[1])
                .max(1),
            config
                .transcode_jobs
                .map(|value| value as usize)
                .unwrap_or(auto.caps[2])
                .max(1),
        ];
        Self { budget, caps }
    }
}

pub fn available_cores() -> usize {
    std::thread::available_parallelism()
        .map(|cores| cores.get())
        .unwrap_or(1)
}

/// Snapshot of scheduler queues/counters for diagnostics and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchedulerSnapshot {
    pub active: [usize; 3],
    pub queued: [usize; 3],
    pub started: u64,
    pub cancelled: u64,
}

#[derive(Clone)]
pub struct PreviewScheduler {
    inner: Arc<Inner>,
}

struct Inner {
    state: Mutex<State>,
    limits: SchedulerLimits,
}

const LANES: usize = 6;

struct State {
    active: [usize; LANES],
    queues: [VecDeque<oneshot::Sender<()>>; LANES],
    started: u64,
    cancelled: u64,
}

impl Default for PreviewScheduler {
    fn default() -> Self {
        Self::new(SchedulerLimits::auto())
    }
}

impl PreviewScheduler {
    pub fn new(limits: SchedulerLimits) -> Self {
        let limits = SchedulerLimits {
            budget: limits.budget.max(1),
            caps: [
                limits.caps[0].max(1),
                limits.caps[1].max(1),
                limits.caps[2].max(1),
            ],
        };
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    active: [0; LANES],
                    queues: std::array::from_fn(|_| VecDeque::new()),
                    started: 0,
                    cancelled: 0,
                }),
                limits,
            }),
        }
    }

    pub fn from_config(config: &PreviewSchedulerConfig) -> Self {
        Self::new(SchedulerLimits::from_config(config))
    }

    pub fn limits(&self) -> SchedulerLimits {
        self.inner.limits
    }

    pub fn snapshot(&self) -> SchedulerSnapshot {
        let state = self.inner.lock();
        let mut active = [0; 3];
        let mut queued = [0; 3];
        for lane in 0..LANES {
            let class = lane % 3;
            active[class] += state.active[lane];
            queued[class] += state.queues[lane].len();
        }
        SchedulerSnapshot {
            active,
            queued,
            started: state.started,
            cancelled: state.cancelled,
        }
    }

    /// Acquires a slot for `class` at REST priority.
    ///
    /// Dropping the returned future before it is granted removes nothing from
    /// the queue immediately; the stale waiter is discarded by the next
    /// dispatch pass without taking a slot. Dropping a granted permit releases
    /// its slot.
    pub async fn acquire(&self, class: PreviewClass) -> PreviewPermit {
        self.acquire_with_origin(class, PreviewOrigin::Rest).await
    }

    /// Acquires a slot for `class` at the given transport priority tier.
    pub async fn acquire_with_origin(
        &self,
        class: PreviewClass,
        origin: PreviewOrigin,
    ) -> PreviewPermit {
        let priority = PreviewPriority::new(class, origin);
        let lane = priority.lane();
        loop {
            let (tx, rx) = oneshot::channel();
            {
                let mut state = self.inner.lock();
                state.queues[lane].push_back(tx);
            }
            self.inner.dispatch();
            if rx.await.is_ok() {
                return PreviewPermit {
                    scheduler: self.clone(),
                    class,
                    origin,
                    lane,
                };
            }
            // The scheduler's state cannot normally disappear while `self`
            // exists; retry rather than ever handing out an untracked permit.
        }
    }

    fn release(&self, lane: usize) {
        {
            let mut state = self.inner.lock();
            let active = &mut state.active[lane];
            *active = active.saturating_sub(1);
        }
        self.inner.dispatch();
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Grants as many waiters as priority/admission rules allow.
    fn dispatch(&self) {
        let mut state = self.lock();
        loop {
            let mut progressed = false;

            for lane in 0..LANES {
                if state.queues[lane].is_empty() {
                    continue;
                }

                let class = lane % 3;
                let other_origin_lane = if lane < 3 { lane + 3 } else { lane - 3 };
                let class_active = state.active[lane] + state.active[other_origin_lane];

                // Only the highest non-empty lane may start. If it is at a
                // class/budget limit, all lower-priority lanes must wait.
                let same_or_higher_active: usize = state.active[..=lane].iter().sum();
                let can_start = class_active < self.limits.caps[class]
                    && same_or_higher_active < self.limits.budget;

                if !can_start {
                    break;
                }

                let Some(waiter) = state.queues[lane].pop_front() else {
                    break;
                };

                if waiter.send(()).is_ok() {
                    state.active[lane] += 1;
                    state.started += 1;
                    let origin = if lane < 3 {
                        PreviewOrigin::Local
                    } else {
                        PreviewOrigin::Rest
                    };
                    tracing::debug!(
                        target: "wepics_server::hubs::scheduler",
                        class = PreviewClass::ALL[class].name(),
                        origin = origin.name(),
                        active = state.active[lane],
                        budget = self.limits.budget,
                        "preview task started"
                    );
                    progressed = true;
                    // Restart from the highest lane so newly queued
                    // higher-priority work always wins the next slot.
                    break;
                }

                // The requester was dropped while queued: discard it and keep
                // looking for runnable work.
                state.cancelled += 1;
                progressed = true;
                break;
            }

            if !progressed {
                break;
            }
        }
    }
}

/// RAII slot obtained from [`PreviewScheduler::acquire`].
pub struct PreviewPermit {
    scheduler: PreviewScheduler,
    class: PreviewClass,
    origin: PreviewOrigin,
    lane: usize,
}

impl PreviewPermit {
    pub fn class(&self) -> PreviewClass {
        self.class
    }

    pub fn origin(&self) -> PreviewOrigin {
        self.origin
    }
}

impl Drop for PreviewPermit {
    fn drop(&mut self) {
        self.scheduler.release(self.lane);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn one_slot() -> PreviewScheduler {
        PreviewScheduler::new(SchedulerLimits {
            budget: 1,
            caps: [1, 1, 1],
        })
    }

    #[tokio::test]
    async fn higher_priority_starts_while_lower_is_active() {
        let scheduler = one_slot();
        let low = scheduler.acquire(PreviewClass::Transcode).await;

        // An image request must not wait for the active transcode.
        let image = tokio::time::timeout(
            Duration::from_millis(200),
            scheduler.acquire(PreviewClass::Image),
        )
        .await
        .expect("image starts over active transcode");
        assert_eq!(scheduler.snapshot().active, [1, 0, 1]);

        drop(image);
        drop(low);
        assert_eq!(scheduler.snapshot().active, [0, 0, 0]);
    }

    #[tokio::test]
    async fn strict_priority_ignores_arrival_order_between_classes() {
        let scheduler = one_slot();
        let held = scheduler.acquire(PreviewClass::Image).await;

        let (order_tx, mut order_rx) = tokio::sync::mpsc::unbounded_channel::<&'static str>();

        // Frame queues first, image arrives second. Once the slot frees, the
        // image must start first.
        let frame = tokio::spawn({
            let scheduler = scheduler.clone();
            let tx = order_tx.clone();
            async move {
                let permit = scheduler.acquire(PreviewClass::VideoFrame).await;
                let _ = tx.send("frame");
                drop(permit);
            }
        });
        tokio::task::yield_now().await;

        let image = tokio::spawn({
            let scheduler = scheduler.clone();
            let tx = order_tx.clone();
            async move {
                let permit = scheduler.acquire(PreviewClass::Image).await;
                let _ = tx.send("image");
                drop(permit);
            }
        });
        tokio::task::yield_now().await;

        assert_eq!(scheduler.snapshot().queued, [1, 1, 0]);
        drop(held);

        assert_eq!(order_rx.recv().await.as_deref(), Some("image"));
        assert_eq!(order_rx.recv().await.as_deref(), Some("frame"));
        image.await.unwrap();
        frame.await.unwrap();
    }

    #[tokio::test]
    async fn cancelled_waiter_is_discarded_without_taking_a_slot() {
        let scheduler = one_slot();
        let held = scheduler.acquire(PreviewClass::Image).await;

        let queued = tokio::spawn({
            let scheduler = scheduler.clone();
            async move {
                let _permit = scheduler.acquire(PreviewClass::VideoFrame).await;
            }
        });
        tokio::task::yield_now().await;
        assert_eq!(scheduler.snapshot().queued[1], 1);

        queued.abort();
        let _ = queued.await;

        // Releasing the slot triggers dispatch, which drops the stale waiter
        // and records cancellation instead of starting it.
        drop(held);
        let snapshot = scheduler.snapshot();
        assert_eq!(snapshot.queued, [0, 0, 0]);
        assert_eq!(snapshot.active, [0, 0, 0]);
        assert_eq!(snapshot.cancelled, 1);
    }

    #[tokio::test]
    async fn local_ipc_previews_always_outrank_rest_previews() {
        let scheduler = one_slot();
        let held = scheduler
            .acquire_with_origin(PreviewClass::Image, PreviewOrigin::Local)
            .await;
        let (order_tx, mut order_rx) = tokio::sync::mpsc::unbounded_channel::<&'static str>();

        // A REST image is queued first, then a local transcode. Even the
        // lowest local class must start before the highest REST class.
        let rest_image = tokio::spawn({
            let scheduler = scheduler.clone();
            let tx = order_tx.clone();
            async move {
                let permit = scheduler
                    .acquire_with_origin(PreviewClass::Image, PreviewOrigin::Rest)
                    .await;
                let _ = tx.send("rest_image");
                drop(permit);
            }
        });
        tokio::task::yield_now().await;
        let local_transcode = tokio::spawn({
            let scheduler = scheduler.clone();
            let tx = order_tx.clone();
            async move {
                let permit = scheduler
                    .acquire_with_origin(PreviewClass::Transcode, PreviewOrigin::Local)
                    .await;
                let _ = tx.send("local_transcode");
                drop(permit);
            }
        });
        tokio::task::yield_now().await;

        drop(held);
        assert_eq!(order_rx.recv().await.as_deref(), Some("local_transcode"));
        assert_eq!(order_rx.recv().await.as_deref(), Some("rest_image"));
        local_transcode.await.unwrap();
        rest_image.await.unwrap();
    }

    #[tokio::test]
    async fn local_transcode_starts_over_active_rest_image() {
        let scheduler = one_slot();
        let rest_image = scheduler
            .acquire_with_origin(PreviewClass::Image, PreviewOrigin::Rest)
            .await;
        let local = tokio::time::timeout(
            Duration::from_millis(200),
            scheduler.acquire_with_origin(PreviewClass::Transcode, PreviewOrigin::Local),
        )
        .await
        .expect("local transcode does not wait for REST image");
        assert_eq!(scheduler.snapshot().active, [1, 0, 1]);
        drop(local);
        drop(rest_image);
    }

    #[tokio::test]
    async fn fifo_inside_one_class() {
        let scheduler = one_slot();
        let held = scheduler.acquire(PreviewClass::Image).await;
        let (order_tx, mut order_rx) = tokio::sync::mpsc::unbounded_channel::<u32>();

        let mut tasks = Vec::new();
        for id in 0..3 {
            tasks.push(tokio::spawn({
                let scheduler = scheduler.clone();
                let tx = order_tx.clone();
                async move {
                    let permit = scheduler.acquire(PreviewClass::Image).await;
                    let _ = tx.send(id);
                    drop(permit);
                }
            }));
            // Ensure enqueue order rather than relying on spawn scheduling.
            tokio::task::yield_now().await;
        }

        drop(held);
        let mut seen = Vec::new();
        for _ in 0..3 {
            seen.push(order_rx.recv().await.unwrap());
        }
        assert_eq!(seen, vec![0, 1, 2]);
        for task in tasks {
            task.await.unwrap();
        }
    }

    #[test]
    fn limits_scale_from_one_to_many_cores() {
        assert_eq!(
            SchedulerLimits::from_cores(1),
            SchedulerLimits {
                budget: 1,
                caps: [1, 1, 1],
            }
        );
        assert_eq!(
            SchedulerLimits::from_cores(4),
            SchedulerLimits {
                budget: 3,
                caps: [3, 2, 1],
            }
        );
        assert_eq!(
            SchedulerLimits::from_cores(8),
            SchedulerLimits {
                budget: 6,
                caps: [6, 2, 2],
            }
        );
    }

    #[test]
    fn config_overrides_win_over_auto_limits() {
        let config = PreviewSchedulerConfig {
            max_jobs: Some(2),
            image_jobs: Some(1),
            frame_jobs: Some(1),
            transcode_jobs: Some(1),
            ffmpeg_threads: Some(1),
        };
        let limits = SchedulerLimits::from_config(&config);
        assert_eq!(
            limits,
            SchedulerLimits {
                budget: 2,
                caps: [1, 1, 1],
            }
        );
    }
}
