//! Persistent desktop-app session: windows, tabs, view/sort and scroll state.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::filters::FilterState;
use crate::NavigationHistory;

pub(crate) const SESSION_VERSION: u32 = 1;

fn default_version() -> u32 {
    SESSION_VERSION
}

fn default_size() -> f32 {
    240.0
}

fn default_sort() -> String {
    "-date".to_string()
}

fn default_layout() -> String {
    "justified".to_string()
}

fn default_orientation() -> String {
    "vertical".to_string()
}

fn default_fit() -> String {
    "fill".to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct SessionFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub active_window: Option<String>,
    #[serde(default)]
    pub windows: Vec<WindowSession>,
    /// Shared debug switch (cards + bottom HUD).
    #[serde(default)]
    pub show_debug: Option<bool>,
    /// Shared hidden-media visibility switch for administrators.
    #[serde(default)]
    pub show_hidden: Option<bool>,
    /// Tags most recently enabled or added by the user inside the app.
    #[serde(default)]
    pub recent_tags: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WindowSession {
    pub key: String,
    pub placement: Option<SavedPlacement>,
    pub active_tab: usize,
    pub tabs: Vec<TabSession>,
    pub backdrop: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct TabSession {
    pub album: String,
    pub album_display: String,
    pub mode: String,
    pub orientation: String,
    pub fit_mode: String,
    pub target_size: f32,
    pub sort: String,
    #[serde(default)]
    pub nested: bool,
    #[serde(default)]
    pub filters: FilterState,
    #[serde(default)]
    pub history: NavigationHistory,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub breadcrumbs: Vec<BreadcrumbSession>,
}

impl Default for TabSession {
    fn default() -> Self {
        Self {
            album: String::new(),
            album_display: String::new(),
            mode: default_layout(),
            orientation: default_orientation(),
            fit_mode: default_fit(),
            target_size: default_size(),
            sort: default_sort(),
            nested: false,
            filters: FilterState::default(),
            history: NavigationHistory::default(),
            scroll_x: 0.0,
            scroll_y: 0.0,
            breadcrumbs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct BreadcrumbSession {
    pub hash: String,
    pub alias: Option<String>,
    pub label: String,
    pub children: Vec<BreadcrumbChildSession>,
    pub has_children: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct BreadcrumbChildSession {
    pub hash: String,
    pub alias: Option<String>,
    pub label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SavedPlacement {
    pub position: (i32, i32),
    pub content_position: (i32, i32),
    pub content_size: (u32, u32),
    pub scale: f64,
    pub maximized: bool,
    pub minimized: bool,
    pub full_screen: bool,
    pub restore: Option<((i32, i32), (u32, u32))>,
    pub display: Option<((i32, i32), (u32, u32))>,
    pub work_area: Option<((i32, i32), (u32, u32))>,
}

impl Default for SavedPlacement {
    fn default() -> Self {
        Self {
            position: (0, 0),
            content_position: (0, 0),
            content_size: (1280, 840),
            scale: 1.0,
            maximized: false,
            minimized: false,
            full_screen: false,
            restore: None,
            display: None,
            work_area: None,
        }
    }
}

impl From<rune::WindowPlacement> for SavedPlacement {
    fn from(value: rune::WindowPlacement) -> Self {
        Self {
            position: value.position,
            content_position: value.content_position,
            content_size: value.content_size,
            scale: value.scale,
            maximized: value.maximized,
            minimized: value.minimized,
            full_screen: value.full_screen,
            restore: value.restore,
            display: value.display,
            work_area: value.work_area,
        }
    }
}

impl From<SavedPlacement> for rune::WindowPlacement {
    fn from(value: SavedPlacement) -> Self {
        Self {
            position: value.position,
            content_position: value.content_position,
            content_size: value.content_size,
            scale: if value.scale.is_finite() && value.scale > 0.0 {
                value.scale
            } else {
                1.0
            },
            maximized: value.maximized,
            minimized: value.minimized,
            full_screen: value.full_screen,
            restore: value.restore,
            display: value.display,
            work_area: value.work_area,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SessionStore {
    path: PathBuf,
}

impl SessionStore {
    pub(crate) fn from_path(path: PathBuf) -> Self {
        Self { path }
    }

    pub(crate) fn load(&self) -> SessionFile {
        let Ok(text) = fs::read_to_string(&self.path) else {
            return SessionFile::default();
        };
        match serde_json::from_str::<SessionFile>(&text) {
            Ok(mut session) => {
                if session.version == 0 {
                    session.version = SESSION_VERSION;
                }
                for window in &mut session.windows {
                    window.tabs.retain(|tab| !tab.album.trim().is_empty());
                    if window.tabs.is_empty() {
                        window.tabs.push(TabSession::default());
                    }
                    if window.active_tab >= window.tabs.len() {
                        window.active_tab = 0;
                    }
                }
                session
            }
            Err(err) => {
                tracing::warn!(
                    target: "core",
                    path = %self.path.display(),
                    error = %err,
                    "cannot parse session file; starting fresh"
                );
                SessionFile::default()
            }
        }
    }

    pub(crate) fn save(&self, session: &SessionFile) -> Result<(), String> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|err| format!("cannot create `{}`: {err}", parent.display()))?;
        }
        let bytes = serde_json::to_vec_pretty(session)
            .map_err(|err| format!("cannot serialize session: {err}"))?;
        let temp = self.path.with_extension("json.tmp");
        fs::write(&temp, bytes)
            .map_err(|err| format!("cannot write `{}`: {err}", temp.display()))?;
        fs::rename(&temp, &self.path).map_err(|err| {
            let _ = fs::remove_file(&temp);
            format!("cannot replace `{}`: {err}", self.path.display())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trips() {
        let mut session = SessionFile {
            active_window: Some("main".into()),
            show_debug: Some(false),
            recent_tags: vec!["cat".into(), "favorite".into()],
            ..SessionFile::default()
        };
        session.windows.push(WindowSession {
            key: "main".into(),
            placement: Some(SavedPlacement {
                position: (10, 20),
                content_size: (800, 600),
                scale: 1.25,
                ..SavedPlacement::default()
            }),
            active_tab: 1,
            tabs: vec![
                TabSession {
                    album: "good".into(),
                    album_display: "Good".into(),
                    sort: "-size".into(),
                    filters: FilterState {
                        types: vec!["img".into()],
                        size_min_mb: 10.0,
                        ratio_preset: "wide+".into(),
                        album_exclusions: vec![crate::filters::AlbumExclusion {
                            key: "album-hash".into(),
                            label: "Album".into(),
                            enabled: false,
                        }],
                        ..FilterState::default()
                    },
                    history: crate::NavigationHistory {
                        back: vec!["good".into()],
                        forward: vec!["blue".into()],
                    },
                    scroll_y: 120.0,
                    ..TabSession::default()
                },
                TabSession {
                    album: "blue".into(),
                    album_display: "Blue".into(),
                    mode: "masonry".into(),
                    orientation: "horizontal".into(),
                    ..TabSession::default()
                },
            ],
            backdrop: Some("mica".into()),
        });
        let json = serde_json::to_string(&session).unwrap();
        let parsed: SessionFile = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.active_window.as_deref(), Some("main"));
        assert_eq!(parsed.show_debug, Some(false));
        assert_eq!(
            parsed.recent_tags,
            vec!["cat".to_string(), "favorite".to_string()]
        );
        assert_eq!(parsed.windows[0].tabs.len(), 2);
        assert_eq!(parsed.windows[0].active_tab, 1);
        assert_eq!(parsed.windows[0].tabs[1].album, "blue");
        assert_eq!(parsed.windows[0].tabs[0].scroll_y, 120.0);
        assert_eq!(parsed.windows[0].tabs[0].filters.types, vec!["img".to_string()]);
        assert_eq!(parsed.windows[0].tabs[0].filters.size_min_mb, 10.0);
        assert_eq!(parsed.windows[0].tabs[0].filters.ratio_preset, "wide+");
        assert_eq!(
            parsed.windows[0].tabs[0].filters.album_exclusions,
            vec![crate::filters::AlbumExclusion {
                key: "album-hash".into(),
                label: "Album".into(),
                enabled: false,
            }]
        );
        assert_eq!(
            parsed.windows[0].tabs[0].history,
            crate::NavigationHistory {
                back: vec!["good".into()],
                forward: vec!["blue".into()],
            }
        );
    }

    #[test]
    fn save_is_atomic_and_reloads() {
        let dir = std::env::temp_dir().join(format!(
            "wepics-session-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = SessionStore {
            path: dir.join("nested").join("session.json"),
        };
        let session = SessionFile {
            active_window: Some("main".into()),
            windows: vec![WindowSession {
                key: "main".into(),
                tabs: vec![TabSession {
                    album: "good".into(),
                    ..TabSession::default()
                }],
                ..WindowSession::default()
            }],
            ..SessionFile::default()
        };
        store.save(&session).unwrap();
        assert!(!store.path.with_extension("json.tmp").exists());
        let loaded = store.load();
        assert_eq!(loaded.windows.len(), 1);
        assert_eq!(loaded.windows[0].tabs[0].album, "good");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_session_falls_back_to_default() {
        let dir = std::env::temp_dir().join(format!(
            "wepics-session-corrupt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");
        fs::write(&path, b"not json").unwrap();
        let store = SessionStore { path };
        let loaded = store.load();
        assert!(loaded.windows.is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
