use crate::*;

#[derive(Clone, Debug)]
pub(crate) struct BreadcrumbChild {
    pub(crate) hash: String,
    pub(crate) alias: Option<String>,
    pub(crate) label: String,
}


#[derive(Clone, Debug)]
pub(crate) struct Breadcrumb {
    pub(crate) hash: String,
    pub(crate) alias: Option<String>,
    pub(crate) label: String,
    pub(crate) children: Vec<BreadcrumbChild>,
    pub(crate) has_children: bool,
}


impl Breadcrumb {
    pub(crate) fn key(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.hash)
    }

    pub(crate) fn to_session(&self) -> BreadcrumbSession {
        BreadcrumbSession {
            hash: self.hash.clone(),
            alias: self.alias.clone(),
            label: self.label.clone(),
            children: self
                .children
                .iter()
                .map(|child| BreadcrumbChildSession {
                    hash: child.hash.clone(),
                    alias: child.alias.clone(),
                    label: child.label.clone(),
                })
                .collect(),
            has_children: self.has_children,
        }
    }

    pub(crate) fn from_session(session: BreadcrumbSession) -> Self {
        Self {
            hash: session.hash,
            alias: session.alias,
            label: session.label,
            children: session
                .children
                .into_iter()
                .map(|child| BreadcrumbChild {
                    hash: child.hash,
                    alias: child.alias,
                    label: child.label,
                })
                .collect(),
            has_children: session.has_children,
        }
    }
}


#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct NavigationHistory {
    #[serde(default)]
    pub back: Vec<String>,
    #[serde(default)]
    pub forward: Vec<String>,
}


impl NavigationHistory {
    pub(crate) fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub(crate) fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub(crate) fn push(&mut self, current: &str, next: &str) {
        let current = current.trim();
        let next = next.trim();
        if current.is_empty() || next.is_empty() || current == next {
            return;
        }
        if self.back.len() >= HISTORY_LIMIT {
            self.back.remove(0);
        }
        self.back.push(current.to_string());
        self.forward.clear();
    }

    pub(crate) fn back(&mut self, current: &str) -> Option<String> {
        let target = self.back.pop()?;
        if self.forward.len() >= HISTORY_LIMIT {
            self.forward.remove(0);
        }
        self.forward.push(current.to_string());
        Some(target)
    }

    pub(crate) fn forward(&mut self, current: &str) -> Option<String> {
        let target = self.forward.pop()?;
        if self.back.len() >= HISTORY_LIMIT {
            self.back.remove(0);
        }
        self.back.push(current.to_string());
        Some(target)
    }
}

impl AppState {
    pub(crate) fn switch_album(&mut self, raw: &str, tx: &mut Tx) {
        self.switch_album_internal(raw, true, tx);
    }

    pub(crate) fn switch_album_internal(&mut self, raw: &str, record_history: bool, tx: &mut Tx) {
        let album = raw.trim().trim_matches('/').to_string();
        if album.is_empty() {
            return;
        }
        if album == self.album {
            self.breadcrumb_menu = None;
            tx.instant();
            return;
        }
        if record_history {
            self.history.push(&self.album, &album);
        }
        self.album = album;
        self.album_display = self.album.clone();
        self.breadcrumbs.clear();
        self.album_path = None;
        self.album_info_loaded = false;
        self.album_indexed = false;
        self.album_syncing = false;
        self.album_direct_media = 0;
        self.album_nested_media = 0;
        self.album_rating_level = None;
        self.last_sync_poll = -100.0;
        self.breadcrumb_menu = None;
        self.breadcrumb_zone_hover = false;
        self.breadcrumb_bar_hover = false;
        self.breadcrumb_reveal_until = None;
        self.breadcrumb_scrolled_hidden = false;
        self.filter_open = false;
        self.filter_resolution_open = false;
        self.filter_ratio_open = false;
        self.filter_hover_number = None;
        self.filter_album_error = None;
        self.status = format!("Loading album `{}`…", self.album);
        tracing::info!(target: "core", album = %self.album, "album selected");
        self.reset_media(tx);
        self.save_active_tab();
        self.sync_window_session();
    }

    pub(crate) fn can_go_back(&self) -> bool {
        self.history.can_back()
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        self.history.can_forward()
    }

    pub(crate) fn parent_album_key(&self) -> Option<String> {
        if self.breadcrumbs.len() < 2 {
            return None;
        }
        Some(self.breadcrumbs[self.breadcrumbs.len() - 2].key().to_string())
    }

    pub(crate) fn navigate_history_back(&mut self, tx: &mut Tx) -> bool {
        let current = self.album.clone();
        let Some(target) = self.history.back(&current) else {
            return false;
        };
        self.breadcrumb_menu = None;
        self.switch_album_internal(&target, false, tx);
        true
    }

    pub(crate) fn navigate_history_forward(&mut self, tx: &mut Tx) -> bool {
        let current = self.album.clone();
        let Some(target) = self.history.forward(&current) else {
            return false;
        };
        self.breadcrumb_menu = None;
        self.switch_album_internal(&target, false, tx);
        true
    }

    pub(crate) fn reload_album(&mut self, tx: &mut Tx) {
        self.breadcrumb_menu = None;
        self.settings_open = false;
        self.sort_open = false;
        self.filter_open = false;
        self.filter_resolution_open = false;
        self.filter_ratio_open = false;
        self.filter_hover_number = None;
        self.media_menu = None;
        self.last_sync_poll = -100.0;
        self.save_active_tab_meta();
        self.sync_window_session();
        self.reset_media(tx);
    }

    pub(crate) fn horizontal_breadcrumbs_visible(&self) -> bool {
        if self.breadcrumb_menu.is_some() || self.breadcrumb_bar_hover {
            return true;
        }
        if self.breadcrumb_scrolled_hidden {
            return false;
        }
        self.breadcrumb_reveal_until
            .is_some_and(|until| Instant::now() < until)
    }

    pub(crate) fn reveal_horizontal_breadcrumbs(&mut self) {
        self.breadcrumb_scrolled_hidden = false;
        self.breadcrumb_reveal_until = Some(Instant::now() + Duration::from_secs(3));
    }

    pub(crate) fn navigate_breadcrumb(&mut self, key: &str, tx: &mut Tx) {
        self.breadcrumb_menu = None;
        if self.album == key {
            tx.instant();
            return;
        }
        self.switch_album(key, tx);
    }
}
