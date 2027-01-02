use crate::*;

#[derive(Clone)]
pub(crate) enum ClosedEntry {
    Tab(Box<TabSession>),
    Window(Box<WindowSession>),
}


pub(crate) struct WindowRegistry {
    pub(crate) windows: HashMap<String, WindowSession>,
    pub(crate) order: Vec<String>,
    pub(crate) active_window: Option<String>,
    pub(crate) pending_tab_removals: Vec<(String, u64)>,
    pub(crate) closed: Vec<ClosedEntry>,
    pub(crate) dirty: bool,
    pub(crate) last_save: Option<Instant>,
}


pub(crate) struct AppShared {
    pub(crate) connection: AppConnection,
    pub(crate) session: SessionStore,
    pub(crate) show_debug: AtomicBool,
    pub(crate) show_hidden: AtomicBool,
    pub(crate) recent_tags: Mutex<Vec<String>>,
    pub(crate) next_tab_id: AtomicU64,
    pub(crate) next_window_id: AtomicU64,
    pub(crate) registry: Mutex<WindowRegistry>,
}


impl AppShared {
    pub(crate) fn new(
        connection: AppConnection,
        session: SessionStore,
        show_debug: bool,
        show_hidden: bool,
        recent_tags: Vec<String>,
        windows: &[WindowSession],
        active_window: Option<String>,
    ) -> Arc<Self> {
        let mut registry = WindowRegistry {
            windows: HashMap::new(),
            order: Vec::new(),
            active_window,
            pending_tab_removals: Vec::new(),
            closed: Vec::new(),
            dirty: false,
            last_save: None,
        };
        for window in windows {
            registry.order.push(window.key.clone());
            registry.windows.insert(window.key.clone(), window.clone());
        }
        Arc::new(Self {
            connection,
            session,
            show_debug: AtomicBool::new(show_debug),
            show_hidden: AtomicBool::new(show_hidden),
            recent_tags: Mutex::new(recent_tags),
            next_tab_id: AtomicU64::new(1),
            next_window_id: AtomicU64::new(1),
            registry: Mutex::new(registry),
        })
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, WindowRegistry> {
        self.registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn new_tab_id(&self) -> u64 {
        self.next_tab_id.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn allocate_window_key(&self) -> String {
        loop {
            let id = self.next_window_id.fetch_add(1, Ordering::Relaxed);
            let key = format!("win-{id}");
            if !self.lock().windows.contains_key(&key) {
                return key;
            }
        }
    }

    pub(crate) fn show_debug(&self) -> bool {
        self.show_debug.load(Ordering::Relaxed)
    }

    pub(crate) fn set_show_debug(&self, value: bool) {
        self.show_debug.store(value, Ordering::Relaxed);
        self.lock().dirty = true;
    }

    pub(crate) fn show_hidden(&self) -> bool {
        self.show_hidden.load(Ordering::Relaxed)
    }

    pub(crate) fn set_show_hidden(&self, value: bool) {
        self.show_hidden.store(value, Ordering::Relaxed);
        self.lock().dirty = true;
    }

    pub(crate) fn recent_tags(&self) -> Vec<String> {
        self.recent_tags
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub(crate) fn push_recent_tag(&self, name: &str) {
        let name = name.trim().trim_start_matches('#').to_ascii_lowercase();
        if name.is_empty() {
            return;
        }
        {
            let mut recent = self
                .recent_tags
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            recent.retain(|tag| !tag.eq_ignore_ascii_case(&name));
            recent.insert(0, name);
            recent.truncate(RECENT_TAG_LIMIT);
        }
        self.lock().dirty = true;
    }

    pub(crate) fn sync_window(&self, snapshot: WindowSession) {
        let mut registry = self.lock();
        if !registry.order.contains(&snapshot.key) {
            registry.order.push(snapshot.key.clone());
        }
        registry.windows.insert(snapshot.key.clone(), snapshot);
        registry.dirty = true;
    }

    pub(crate) fn restore_extra_windows(shared: Arc<AppShared>, windows: &[WindowSession]) {
        for window in windows {
            let focus = shared
                .lock()
                .active_window
                .as_deref()
                .is_some_and(|active| active == window.key);
            open_window_session(shared.clone(), window.clone(), None, focus);
        }
    }

    /// Remove a closed window from the live registry. When it was the last
    /// open window, keep its snapshot so closing the final window still
    /// persists the session for the next launch.
    pub(crate) fn close_window(&self, key: &str, snapshot: WindowSession, record_closed: bool) {
        let mut registry = self.lock();
        let is_last =
            registry.order.len() <= 1 && registry.order.first().map(String::as_str) == Some(key);
        if is_last {
            registry.windows.insert(key.to_string(), snapshot);
            if registry.order.is_empty() {
                registry.order.push(key.to_string());
            }
            registry.dirty = true;
            return;
        }
        if record_closed {
            if registry.closed.len() >= CLOSED_STACK_LIMIT {
                registry.closed.remove(0);
            }
            registry.closed.push(ClosedEntry::Window(Box::new(snapshot)));
        }
        registry.windows.remove(key);
        registry.order.retain(|item| item != key);
        if registry.active_window.as_deref() == Some(key) {
            registry.active_window = registry.order.last().cloned();
        }
        registry
            .pending_tab_removals
            .retain(|(window, _)| window != key);
        registry.dirty = true;
    }

    pub(crate) fn push_closed_tab(&self, tab: TabSession) {
        let mut registry = self.lock();
        if registry.closed.len() >= CLOSED_STACK_LIMIT {
            registry.closed.remove(0);
        }
        registry.closed.push(ClosedEntry::Tab(Box::new(tab)));
    }

    pub(crate) fn pop_closed(&self) -> Option<ClosedEntry> {
        self.lock().closed.pop()
    }

    pub(crate) fn request_tab_removal(&self, source_window: String, tab_id: u64) {
        let mut registry = self.lock();
        registry.pending_tab_removals.push((source_window, tab_id));
        registry.dirty = true;
    }

    pub(crate) fn take_tab_removals(&self, window: &str) -> Vec<u64> {
        let mut registry = self.lock();
        let mut removed = Vec::new();
        registry.pending_tab_removals.retain(|(source, tab_id)| {
            if source == window {
                removed.push(*tab_id);
                false
            } else {
                true
            }
        });
        removed
    }

    pub(crate) fn set_active_window(&self, key: &str) {
        let mut registry = self.lock();
        if registry.active_window.as_deref() != Some(key) {
            registry.active_window = Some(key.to_string());
            registry.dirty = true;
        }
    }

    pub(crate) fn flush_session(&self, force: bool) {
        let now = Instant::now();
        let recent_tags = self.recent_tags();
        let mut registry = self.lock();
        if !registry.dirty {
            return;
        }
        if !force
            && registry
                .last_save
                .is_some_and(|last| now.duration_since(last) < Duration::from_millis(450))
        {
            return;
        }
        let windows = registry
            .order
            .iter()
            .filter_map(|key| registry.windows.get(key).cloned())
            .collect::<Vec<_>>();
        let session = SessionFile {
            version: session::SESSION_VERSION,
            active_window: registry.active_window.clone(),
            windows,
            show_debug: Some(self.show_debug()),
            show_hidden: Some(self.show_hidden()),
            recent_tags,
        };
        match self.session.save(&session) {
            Ok(()) => {
                registry.dirty = false;
                registry.last_save = Some(now);
            }
            Err(err) => {
                tracing::warn!(target: "core", error = %err, "cannot save app session");
            }
        }
    }
}
