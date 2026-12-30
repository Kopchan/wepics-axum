use crate::*;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AlbumRef {
    pub(crate) hash: String,
    #[serde(default)]
    pub(crate) alias: Option<String>,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) path: Option<String>,
    #[serde(default)]
    pub(crate) rating_level: Option<i64>,
}


#[derive(Clone, Debug, Deserialize)]
pub(crate) struct MediaItem {
    pub(crate) hash: String,
    pub(crate) sign: String,
    pub(crate) exp: i64,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) ext: String,
    #[serde(rename = "type")]
    pub(crate) media_type: String,
    pub(crate) width: i64,
    pub(crate) height: i64,
    #[serde(default)]
    pub(crate) ratio: Option<f64>,
    #[serde(default)]
    pub(crate) size: i64,
    #[serde(default)]
    pub(crate) date: Option<String>,
    #[serde(default)]
    pub(crate) rating_level: Option<i64>,
    #[serde(default)]
    pub(crate) duration: Option<f64>,
    #[serde(default)]
    pub(crate) bitrate: Option<f64>,
    #[serde(default)]
    pub(crate) framerate: Option<f64>,
    #[serde(default)]
    pub(crate) codec: Option<String>,
    #[serde(default)]
    pub(crate) tags: Vec<String>,
    #[serde(default)]
    pub(crate) hidden: bool,
    #[serde(default)]
    pub(crate) album: Option<AlbumRef>,
}


#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ThumbCorners {
    pub(crate) top_left: bool,
    pub(crate) top_right: bool,
    pub(crate) bottom_left: bool,
    pub(crate) bottom_right: bool,
}


impl MediaItem {
    pub(crate) fn key(&self, context_album: &str) -> String {
        let album = self
            .album
            .as_ref()
            .map_or(context_album, |a| a.hash.as_str());
        format!("{album}:{}", self.hash)
    }

    pub(crate) fn file_name(&self) -> Option<String> {
        let name = self.name.trim();
        if name.is_empty() {
            return None;
        }
        let ext = self.ext.trim().trim_start_matches('.');
        if ext.is_empty() {
            Some(name.to_string())
        } else {
            Some(format!("{name}.{ext}"))
        }
    }

    pub(crate) fn aspect(&self) -> f32 {
        let a = if self.height > 0 {
            self.width as f64 / self.height as f64
        } else {
            self.ratio.unwrap_or(1.0)
        };
        if a.is_finite() && a > 0.0 {
            a.clamp(0.05, 20.0) as f32
        } else {
            1.0
        }
    }
}


#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TagInfo {
    pub(crate) name: String,
}


#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MediaMenuInfo {
    #[serde(default)]
    pub(crate) attached: Vec<String>,
    #[serde(default)]
    pub(crate) tags: Vec<TagInfo>,
    #[serde(default)]
    pub(crate) ratings: Vec<RatingInfo>,
}


#[derive(Clone, Debug)]
pub(crate) enum MenuAnchor {
    Point(f32, f32),
    Card(String),
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MediaMenuNav {
    Input,
    Dropdown(usize),
    Tag(usize),
    Action(usize),
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MediaMenuAction {
    OpenWith,
    ToggleHidden,
    ExcludeAlbum,
    RatingToggle,
    RatingNone,
    Rating { id: i64, level: i64 },
    CopyFile,
    CopyPath,
}


pub(crate) struct MediaContextMenu {
    pub(crate) tab_id: u64,
    pub(crate) epoch: u64,
    pub(crate) id: u64,
    pub(crate) seq: u64,
    pub(crate) item_key: String,
    pub(crate) sign_album: String,
    pub(crate) item: MediaItem,
    pub(crate) anchor: MenuAnchor,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
    pub(crate) attached: Vec<String>,
    pub(crate) tags: Vec<TagInfo>,
    pub(crate) ratings: Vec<RatingInfo>,
    pub(crate) rating_open: bool,
    pub(crate) nav: MediaMenuNav,
}


#[derive(Debug, Deserialize)]
pub(crate) struct MediaPage {
    pub(crate) total: i64,
    pub(crate) items: Vec<MediaItem>,
    #[serde(default, rename = "newCount")]
    pub(crate) new_count: i64,
    #[serde(default, rename = "deletedCount")]
    pub(crate) deleted_count: i64,
    #[serde(default, rename = "checkedAt")]
    pub(crate) checked_at: Option<String>,
}


#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AlbumLookupInfo {
    pub(crate) hash: String,
    #[serde(default)]
    pub(crate) alias: Option<String>,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) title: Option<String>,
}


impl AlbumLookupInfo {
    pub(crate) fn display_label(&self) -> String {
        album_display_label(
            self.title.as_deref(),
            &self.name,
            self.alias.as_deref(),
            &self.hash,
        )
    }
}


pub(crate) fn album_display_label(
    title: Option<&str>,
    name: &str,
    alias: Option<&str>,
    hash: &str,
) -> String {
    title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            let name = name.trim();
            (!name.is_empty()).then_some(name)
        })
        .or_else(|| {
            alias
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .unwrap_or(hash)
        .to_string()
}


#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct IndexEvent {
    pub(crate) job_id: u64,
    pub(crate) root_hash: String,
    pub(crate) album_hash: String,
    pub(crate) album_name: String,
    pub(crate) phase: String,
    pub(crate) files_done: u64,
    pub(crate) files_total: u64,
    pub(crate) dirs_done: u64,
    pub(crate) dirs_total: u64,
    pub(crate) album_files_done: u64,
    pub(crate) album_files_total: u64,
    pub(crate) album_dirs_done: u64,
    pub(crate) album_dirs_total: u64,
    pub(crate) nested: bool,
    pub(crate) existing_albums: u64,
    pub(crate) existing_media: u64,
    pub(crate) new_albums: u64,
    pub(crate) new_media: u64,
    pub(crate) deleted_albums: u64,
    pub(crate) deleted_media: u64,
    pub(crate) albums_done: u64,
    pub(crate) albums_total: u64,
    pub(crate) walk_done: u64,
    pub(crate) walk_total: u64,
    pub(crate) changed: bool,
    pub(crate) current: Option<String>,
    pub(crate) duration_secs: f64,
    pub(crate) done: bool,
    pub(crate) error: Option<String>,
}


#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct IndexStatus {
    pub(crate) active: Vec<IndexEvent>,
    pub(crate) recent: Vec<IndexEvent>,
}


#[derive(Debug)]
pub(crate) enum ThumbFetchError {
    LinkExpired(String),
    Other(String),
}


impl ThumbFetchError {
    pub(crate) fn message(&self) -> &str {
        match self {
            Self::LinkExpired(message) | Self::Other(message) => message,
        }
    }

    pub(crate) fn link_expired(&self) -> bool {
        matches!(self, Self::LinkExpired(_))
    }
}


#[derive(Debug)]
pub(crate) struct RefreshedMedia {
    pub(crate) items: Vec<MediaItem>,
    pub(crate) total: i64,
    pub(crate) checked_at: Option<String>,
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MediaQuerySpec {
    pub(crate) sort: String,
    pub(crate) media_type: Option<String>,
    pub(crate) filter: Option<String>,
    pub(crate) exclude: Option<String>,
    pub(crate) nested: bool,
    pub(crate) show_hidden: bool,
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefreshReason {
    LinkExpired,
    IndexChanged,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct AlbumNode {
    pub(crate) hash: String,
    pub(crate) alias: Option<String>,
    pub(crate) name: String,
    pub(crate) path_name: String,
    pub(crate) title: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) rating_level: Option<i64>,
    pub(crate) ancestors: Option<Vec<AlbumNode>>,
    pub(crate) children: Option<Vec<AlbumNode>>,
    pub(crate) stats: AlbumStatsNode,
    pub(crate) indexed_at: Option<String>,
    pub(crate) sync: Option<String>,
}


#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct AlbumStatsNode {
    pub(crate) direct: AlbumCountsNode,
    pub(crate) nested: AlbumCountsNode,
}


#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct AlbumCountsNode {
    pub(crate) medias_count: i64,
    pub(crate) albums_count: i64,
}


#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct AlbumChildrenPage {
    #[serde(default)]
    pub(crate) items: Vec<AlbumNode>,
}


#[derive(Clone, Debug)]
pub(crate) struct FetchedAlbum {
    pub(crate) display: String,
    pub(crate) breadcrumbs: Vec<Breadcrumb>,
    pub(crate) album_path: Option<String>,
    pub(crate) indexed: bool,
    pub(crate) syncing: bool,
    pub(crate) direct_media: i64,
    pub(crate) nested_media: i64,
    pub(crate) rating_level: Option<i64>,
}

pub(crate) fn album_label(node: &AlbumNode, fallback: &str) -> String {
    node.title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            let path_name = node.path_name.trim();
            (!path_name.is_empty()).then_some(path_name)
        })
        .or_else(|| {
            let name = node.name.trim();
            (!name.is_empty()).then_some(name)
        })
        .unwrap_or(fallback)
        .to_string()
}


pub(crate) fn node_key(node: &AlbumNode) -> String {
    node.alias
        .as_deref()
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| node.hash.clone())
}


pub(crate) fn clean_alias(alias: &Option<String>) -> Option<String> {
    alias
        .as_deref()
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .map(str::to_string)
}


pub(crate) fn build_fetched_album(
    root: AlbumNode,
    fetched_children: &HashMap<String, Vec<AlbumNode>>,
) -> FetchedAlbum {
    let mut path: Vec<&AlbumNode> = root.ancestors.iter().flatten().collect();
    path.push(&root);
    let mut breadcrumbs = Vec::with_capacity(path.len());
    for (index, node) in path.iter().enumerate() {
        let mut child_nodes = fetched_children
            .get(&node.hash)
            .cloned()
            .or_else(|| node.children.clone())
            .unwrap_or_default();
        if let Some(next) = path.get(index + 1)
            && !child_nodes.iter().any(|child| child.hash == next.hash)
        {
            child_nodes.push((*next).clone());
        }
        let children = child_nodes
            .iter()
            .map(|child| BreadcrumbChild {
                hash: child.hash.clone(),
                alias: clean_alias(&child.alias),
                label: album_label(child, &node_key(child)),
            })
            .collect::<Vec<_>>();
        let has_children = !children.is_empty();
        breadcrumbs.push(Breadcrumb {
            hash: node.hash.clone(),
            alias: clean_alias(&node.alias),
            label: album_label(node, &node_key(node)),
            children,
            has_children,
        });
    }
    let display = breadcrumbs
        .last()
        .map(|crumb| crumb.label.clone())
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| album_label(&root, &node_key(&root)));
    let album_path = root
        .path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_string);
    FetchedAlbum {
        display,
        breadcrumbs,
        album_path,
        indexed: root
            .indexed_at
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty()),
        syncing: root.sync.as_deref().is_some_and(|value| {
            let value = value.trim();
            !value.is_empty() && !value.eq_ignore_ascii_case("fresh")
        }),
        direct_media: root.stats.direct.medias_count,
        nested_media: root.stats.nested.medias_count,
        rating_level: root.rating_level,
    }
}
