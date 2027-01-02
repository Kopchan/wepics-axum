//! Deduplicated thumbnail/frame generation scheduled by priority class.
//!
//! Identical keys share one background task. The shared
//! [`PreviewScheduler`](super::PreviewScheduler) bounds concurrency and runs
//! image renders above video-frame extraction. If every caller waiting for a
//! queued task disappears, the task is discarded before it starts.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

use super::scheduler::{PreviewClass, PreviewOrigin, PreviewScheduler};

type ThumbPayload = Result<Arc<Vec<u8>>, String>;

/// Deduplicates concurrent thumbnail/frame generation requests for the same key.
#[derive(Clone)]
pub struct ThumbHub {
    in_flight: Arc<Mutex<HashMap<String, Arc<ActiveThumb>>>>,
    scheduler: PreviewScheduler,
}

struct ActiveThumb {
    tx: watch::Sender<Option<ThumbPayload>>,
}

/// Removes the map entry when the generation task ends, unless a newer job
/// replaced it first.
struct InFlightGuard {
    in_flight: Arc<Mutex<HashMap<String, Arc<ActiveThumb>>>>,
    key: String,
    job: Arc<ActiveThumb>,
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

impl Default for ThumbHub {
    fn default() -> Self {
        Self::new(PreviewScheduler::default())
    }
}

impl ThumbHub {
    pub fn new(scheduler: PreviewScheduler) -> Self {
        Self {
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            scheduler,
        }
    }

    pub fn scheduler(&self) -> &PreviewScheduler {
        &self.scheduler
    }

    /// Backwards-compatible entry point used by tests and still-image callers.
    pub async fn get_or_generate<F, Fut>(
        &self,
        key: String,
        generator: F,
    ) -> Result<Arc<Vec<u8>>, String>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<Vec<u8>, String>> + Send + 'static,
    {
        self.get_or_generate_class(PreviewClass::Image, key, generator)
            .await
    }

    /// Gets or generates `key` in the given priority class at REST priority.
    pub async fn get_or_generate_class<F, Fut>(
        &self,
        class: PreviewClass,
        key: String,
        generator: F,
    ) -> Result<Arc<Vec<u8>>, String>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<Vec<u8>, String>> + Send + 'static,
    {
        self.get_or_generate_priority(class, PreviewOrigin::Rest, key, generator)
            .await
    }

    /// Gets or generates `key` with an explicit transport priority tier.
    pub async fn get_or_generate_priority<F, Fut>(
        &self,
        class: PreviewClass,
        origin: PreviewOrigin,
        key: String,
        generator: F,
    ) -> Result<Arc<Vec<u8>>, String>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<Vec<u8>, String>> + Send + 'static,
    {
        let mut rx = {
            let mut map = self
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());

            if let Some(existing) = map.get(&key) {
                existing.tx.subscribe()
            } else {
                let (tx, rx) = watch::channel(None);
                let job = Arc::new(ActiveThumb { tx });
                map.insert(key.clone(), Arc::clone(&job));

                let guard = InFlightGuard {
                    in_flight: Arc::clone(&self.in_flight),
                    key,
                    job: Arc::clone(&job),
                };
                let scheduler = self.scheduler.clone();

                tokio::spawn(async move {
                    let _guard = guard;

                    // Wait for a scheduler slot. If every waiting caller has
                    // dropped, discard the queued job instead of spending CPU.
                    let permit = tokio::select! {
                        permit = scheduler.acquire_with_origin(class, origin) => permit,
                        _ = job.tx.closed() => return,
                    };
                    if job.tx.receiver_count() == 0 {
                        drop(permit);
                        return;
                    }

                    let outcome = generator().await.map(Arc::new);
                    let _ = job.tx.send(Some(outcome));
                    drop(permit);
                });

                rx
            }
        };

        loop {
            if let Some(result) = rx.borrow().clone() {
                return result;
            }
            if rx.changed().await.is_err() {
                return Err("thumbnail generation task panicked or aborted".into());
            }
        }
    }
}
