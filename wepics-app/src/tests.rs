use crate::*;

use super::*;

fn job(album: &str, key: &str) -> VideoJob {
    VideoJob {
        tab_id: 1,
        context_album: album.to_string(),
        key: key.to_string(),
        item_key: key.to_string(),
        sign_album: album.to_string(),
        media_hash: key.to_string(),
        spec: "w480".to_string(),
    }
}

fn video_item(
    ext: &str,
    codec: &str,
    width: i64,
    height: i64,
    size: i64,
    duration: Option<f64>,
    bitrate: Option<f64>,
) -> MediaItem {
    MediaItem {
        hash: "hash".into(),
        sign: "sign".into(),
        exp: 0,
        name: "clip".into(),
        ext: ext.into(),
        media_type: "video".into(),
        width,
        height,
        ratio: None,
        size,
        date: None,
        rating_level: None,
        duration,
        bitrate,
        framerate: None,
        codec: Some(codec.into()),
        tags: Vec::new(),
        hidden: false,
        album: None,
    }
}

fn estimate(bitrate_kbps: u32) -> TranscodeEstimateInfo {
    TranscodeEstimateInfo {
        direction: "h".into(),
        size: 240,
        width: 670,
        height: 240,
        bitrate_kbps,
    }
}

#[test]
fn video_original_format_allowlist_covers_open_codecs() {
    for (ext, codec) in [
        ("mp4", "h264"),
        ("m4v", "h265"),
        ("mov", "av1"),
        ("mp4", "vp9"),
        ("webm", "vp8"),
        ("webm", "vp9"),
        ("webm", "av1"),
        ("mkv", "h264"),
        ("mkv", "h265"),
        ("mkv", "vp8"),
        ("mkv", "vp9"),
        ("mkv", "av1"),
        ("MP4", "H264"),
    ] {
        let item = video_item(ext, codec, 1000, 358, 1_000, Some(5.0), None);
        assert!(
            video_original_format_compatible(&item),
            "{ext}/{codec} should be allowed"
        );
    }
    for (ext, codec) in [
        ("webm", "h264"),
        ("avi", "h264"),
        ("mp4", "mpeg4"),
        ("mp4", ""),
        ("", "h264"),
    ] {
        let item = video_item(ext, codec, 1000, 358, 1_000, Some(5.0), None);
        assert!(
            !video_original_format_compatible(&item),
            "{ext}/{codec} should fall back to preview"
        );
    }
}

#[test]
fn video_original_size_uses_next_tier_strictly() {
    let height_358 = video_item("mp4", "h264", 1000, 358, 1_000, Some(5.0), None);
    let height_360 = video_item("mp4", "h264", 1000, 360, 1_000, Some(5.0), None);
    assert!(video_original_size_eligible(&height_358, 'h', 240));
    assert!(!video_original_size_eligible(&height_360, 'h', 240));

    let width_358 = video_item("mp4", "h264", 358, 1000, 1_000, Some(5.0), None);
    let width_360 = video_item("mp4", "h264", 360, 1000, 1_000, Some(5.0), None);
    assert!(video_original_size_eligible(&width_358, 'w', 240));
    assert!(!video_original_size_eligible(&width_360, 'w', 240));

    let width_1619 = video_item("mp4", "h264", 1619, 1000, 1_000, Some(5.0), None);
    let width_1620 = video_item("mp4", "h264", 1620, 1000, 1_000, Some(5.0), None);
    assert!(video_original_size_eligible(&width_1619, 'w', 1080));
    assert!(!video_original_size_eligible(&width_1620, 'w', 1080));

    let missing = video_item("mp4", "h264", 0, 358, 1_000, Some(5.0), None);
    assert!(!video_original_size_eligible(&missing, 'w', 240));
    assert_eq!(parse_video_preview_spec("h240"), Some(('h', 240)));
    assert_eq!(parse_video_preview_spec("w480"), Some(('w', 480)));
    assert_eq!(parse_video_preview_spec("x240"), None);
    assert_eq!(parse_video_preview_spec("h0"), None);
}

#[test]
fn video_original_bitrate_allows_exactly_150_percent() {
    let mut item = video_item(
        "mp4",
        "h264",
        1000,
        358,
        187_500,
        Some(1.0),
        Some(1_500_000.0),
    );
    assert!(video_original_bitrate_eligible(&item, &estimate(1_000)));
    item.bitrate = Some(1_500_001.0);
    assert!(!video_original_bitrate_eligible(&item, &estimate(1_000)));

    item.bitrate = None;
    item.size = 187_500;
    item.duration = Some(1.0);
    assert!(video_original_bitrate_eligible(&item, &estimate(1_000)));
    item.duration = None;
    assert!(!video_original_bitrate_eligible(&item, &estimate(1_000)));
    assert!(!video_original_bitrate_eligible(
        &video_item("mp4", "h264", 1000, 358, 1_000, Some(5.0), Some(1.0)),
        &estimate(0)
    ));
}

#[test]
fn navigation_history_tracks_back_forward_and_drops_forward_on_push() {
    let mut history = NavigationHistory::default();
    assert!(!history.can_back());
    assert!(!history.can_forward());
    history.push("good", "port");
    history.push("port", "moe");
    assert!(history.can_back());
    assert!(!history.can_forward());
    assert_eq!(history.back("moe").as_deref(), Some("port"));
    assert_eq!(history.back("port").as_deref(), Some("good"));
    assert!(history.can_forward());
    assert_eq!(history.forward("good").as_deref(), Some("port"));
    assert_eq!(history.forward("port").as_deref(), Some("moe"));
    assert_eq!(history.back("moe").as_deref(), Some("port"));
    history.push("port", "blue");
    assert!(!history.can_forward());
    assert_eq!(
        history.back.as_slice(),
        &["good".to_string(), "port".to_string()]
    );
    assert_eq!(history.forward.len(), 0);
    history.push("blue", "blue");
    assert_eq!(
        history.back.as_slice(),
        &["good".to_string(), "port".to_string()]
    );
}

#[test]
fn legacy_sort_strings_map_to_extended_sort_keys() {
    let (idx, desc, seed) = parse_sort_session("-date");
    assert_eq!(SORT_OPTIONS[idx].key, "date");
    assert!(desc);
    assert_eq!(seed, None);
    assert_eq!(sort_query_string(idx, desc, seed), "-date");

    let (idx, desc, seed) = parse_sort_session("date");
    assert_eq!(SORT_OPTIONS[idx].key, "date");
    assert!(!desc);
    assert_eq!(sort_query_string(idx, desc, seed), "date");

    let (idx, desc, seed) = parse_sort_session("name");
    assert_eq!(SORT_OPTIONS[idx].key, "name");
    assert!(!desc);
    assert_eq!(sort_query_string(idx, desc, seed), "name");

    let (idx, desc, seed) = parse_sort_session("-square");
    assert_eq!(SORT_OPTIONS[idx].key, "square");
    assert!(desc);
    assert_eq!(sort_query_string(idx, desc, seed), "-square");

    let (idx, desc, seed) = parse_sort_session("random:4242");
    assert_eq!(SORT_OPTIONS[idx].key, "random");
    assert!(!desc);
    assert_eq!(seed, Some(4242));
    assert_eq!(sort_query_string(idx, desc, seed), "random:4242");

    let (idx, desc, _seed) = parse_sort_session("random");
    assert_eq!(SORT_OPTIONS[idx].key, "random");
    assert_eq!(sort_query_string(idx, desc, Some(7)), "random:7");
}

#[test]
fn titlebar_tabs_shift_left_before_right_controls() {
    // 356px centered tabs overlap right controls on a 700px titlebar.
    assert_eq!(
        titlebar_left_aligned_width(356.0, 220.0, 700.0, 0.0, 0.0),
        Some(452.0)
    );
    // Wide titlebar: centered tabs fit between left margin and controls.
    assert_eq!(
        titlebar_left_aligned_width(356.0, 220.0, 1200.0, 0.0, 0.0),
        None
    );
    // Leading inset moves the left alignment boundary.
    assert_eq!(
        titlebar_left_aligned_width(500.0, 220.0, 700.0, 40.0, 0.0),
        Some(412.0)
    );
    // Right caption/trailing inset is reserved too.
    assert_eq!(
        titlebar_left_aligned_width(356.0, 220.0, 700.0, 0.0, 100.0),
        Some(352.0)
    );
}

#[test]
fn media_spec_picks_best_axis_for_card_dimensions() {
    // Regression: a very wide 2012x203 card in Justified Vertical was
    // requesting w1080; h240 covers both axes and is the right preview.
    assert_eq!(choose_media_spec(2012.0, 203.0), "h240");
    // The same aspect at a smaller size uses the width cap.
    assert_eq!(choose_media_spec(1000.0, 100.0), "w1080");
    assert_eq!(choose_media_spec(240.0, 240.0), "w240");
    // Both axes need more than the largest tier: pick the highest
    // effective resolution rather than an arbitrary axis.
    assert_eq!(choose_media_spec(3840.0, 2160.0), "h1080");
    assert_eq!(choose_media_spec(2160.0, 3840.0), "w1080");
    // Display scaling is applied before selection.
    assert_eq!(choose_media_spec(2012.0 * 1.25, 203.0 * 1.25), "h360");
    assert_eq!(choose_media_spec(0.0, 0.0), "w144");
}

#[test]
fn video_source_decision_requires_all_conditions() {
    let compatible = video_item(
        "mp4",
        "h264",
        1000,
        358,
        100_000,
        Some(1.0),
        Some(1_000_000.0),
    );
    assert_eq!(
        choose_video_source(&compatible, "h240", None, false),
        VideoSourceDecision::NeedsEstimate
    );
    assert_eq!(
        choose_video_source(
            &compatible,
            "h240",
            Some(&VideoEstimateState::Pending),
            false
        ),
        VideoSourceDecision::NeedsEstimate
    );
    assert_eq!(
        choose_video_source(
            &compatible,
            "h240",
            Some(&VideoEstimateState::Ready(estimate(1_000))),
            false
        ),
        VideoSourceDecision::Original
    );
    assert_eq!(
        choose_video_source(
            &compatible,
            "h240",
            Some(&VideoEstimateState::Ready(estimate(500))),
            false
        ),
        VideoSourceDecision::Preview(VideoPreviewReason::Bitrate)
    );
    assert_eq!(
        choose_video_source(
            &compatible,
            "h240",
            Some(&VideoEstimateState::Failed),
            false
        ),
        VideoSourceDecision::Preview(VideoPreviewReason::EstimateFailed)
    );
    assert_eq!(
        choose_video_source(
            &compatible,
            "h240",
            Some(&VideoEstimateState::Ready(estimate(1_000))),
            true
        ),
        VideoSourceDecision::Preview(VideoPreviewReason::OriginalFailed)
    );

    let incompatible = video_item(
        "mkv",
        "theora",
        1000,
        358,
        100_000,
        Some(1.0),
        Some(1_000_000.0),
    );
    assert_eq!(
        choose_video_source(&incompatible, "h240", None, false),
        VideoSourceDecision::Preview(VideoPreviewReason::Format)
    );

    let too_large = video_item(
        "mp4",
        "h264",
        1000,
        360,
        100_000,
        Some(1.0),
        Some(1_000_000.0),
    );
    assert_eq!(
        choose_video_source(&too_large, "h240", None, false),
        VideoSourceDecision::Preview(VideoPreviewReason::Size)
    );
}

#[test]
fn video_queue_drops_scrolled_jobs_and_cancels_inflight() {
    let queue = VideoQueue::new();
    queue.sync_visible("a", HashSet::from(["k1".to_string(), "k2".to_string()]));
    queue.enqueue(job("a", "k1"));
    queue.enqueue(job("a", "k2"));

    let first = queue.next_job();
    assert_eq!(first.key, "k1");
    let cancel = wepics_protocol::CancelHandle::new();
    assert!(queue.register_cancel(&first, cancel.clone()));

    // k1 scrolled out: its in-flight call is cancelled; k2 stays queued.
    queue.sync_visible("a", HashSet::from(["k2".to_string()]));
    assert!(cancel.is_cancelled());
    assert!(queue.is_pending("k2"));

    let second = queue.next_job();
    assert_eq!(second.key, "k2");
    let cancel2 = wepics_protocol::CancelHandle::new();
    // By the time the worker registers the handle, k2 scrolled out too.
    queue.sync_visible("a", HashSet::new());
    assert!(!queue.register_cancel(&second, cancel2.clone()));

    queue.finish_job(&first.key);
    queue.finish_job(&second.key);
    assert!(!queue.is_pending("k1"));
    assert!(!queue.is_pending("k2"));
}

#[test]
fn video_queue_never_enqueues_stale_or_duplicate_jobs() {
    let queue = VideoQueue::new();
    queue.sync_visible("a", HashSet::from(["k1".to_string()]));
    queue.enqueue(job("a", "k1"));
    queue.enqueue(job("a", "k1"));
    queue.enqueue(job("a", "other"));
    assert_eq!(queue.lock().queued.len(), 1);
    let picked = queue.next_job();
    assert_eq!(picked.key, "k1");
    queue.sync_visible("a", HashSet::from(["k1".to_string()]));
    assert_eq!(queue.lock().queued.len(), 0);
}

#[test]
fn breadcrumbs_include_ancestor_children_and_direct_child_dropdown() {
    let ancestor = AlbumNode {
        hash: "root".into(),
        path_name: "Root".into(),
        ..AlbumNode::default()
    };
    let current = AlbumNode {
        hash: "child".into(),
        alias: Some("child-alias".into()),
        title: Some("Child".into()),
        path_name: "Child".into(),
        ancestors: Some(vec![ancestor]),
        ..AlbumNode::default()
    };
    let mut children = HashMap::new();
    children.insert(
        "child".to_string(),
        vec![AlbumNode {
            hash: "grand".into(),
            title: Some("Grand".into()),
            ..AlbumNode::default()
        }],
    );
    let fetched = build_fetched_album(current, &children);
    assert_eq!(fetched.display, "Child");
    assert_eq!(fetched.breadcrumbs.len(), 2);
    assert_eq!(fetched.breadcrumbs[0].label, "Root");
    assert!(fetched.breadcrumbs[0].has_children);
    assert_eq!(fetched.breadcrumbs[0].children[0].hash, "child");
    assert_eq!(fetched.breadcrumbs[1].key(), "child-alias");
    assert!(fetched.breadcrumbs[1].has_children);
    assert_eq!(fetched.breadcrumbs[1].children[0].label, "Grand");
}

#[test]
fn breadcrumbs_hide_chevron_without_subalbums() {
    let current = AlbumNode {
        hash: "leaf".into(),
        path_name: "Leaf".into(),
        ..AlbumNode::default()
    };
    let fetched = build_fetched_album(current, &HashMap::new());
    assert_eq!(fetched.breadcrumbs.len(), 1);
    assert!(!fetched.breadcrumbs[0].has_children);
    assert!(fetched.breadcrumbs[0].children.is_empty());
}

#[test]
fn album_info_deserializes_index_state_and_media_counts() {
    let node: AlbumNode = serde_json::from_str(
        r#"{
            "hash": "album",
            "alias": "good",
            "name": "Good",
            "pathName": "Good",
            "stats": {
                "direct": {"albumsCount": 4},
                "nested": {"mediasCount": 4223, "albumsCount": 14}
            },
            "indexedAt": "2026-12-29T10:26:41Z",
            "sync": "running"
        }"#,
    )
    .unwrap();
    let fetched = build_fetched_album(node, &HashMap::new());
    assert!(fetched.indexed);
    assert!(fetched.syncing);
    assert_eq!(fetched.direct_media, 0);
    assert_eq!(fetched.nested_media, 4223);

    let fresh: AlbumNode = serde_json::from_str(
        r#"{"hash":"new","name":"New","pathName":"New","stats":{"nested":{"mediasCount":12}}}"#,
    )
    .unwrap();
    let fetched = build_fetched_album(fresh, &HashMap::new());
    assert!(!fetched.indexed);
    assert!(!fetched.syncing);
    assert_eq!(fetched.direct_media, 0);
    assert_eq!(fetched.nested_media, 12);
}

#[test]
fn index_progress_fractions_cover_walk_and_indexing_phases() {
    let mut event = IndexEvent {
        phase: "scanning".into(),
        walk_done: 1,
        walk_total: 4,
        ..IndexEvent::default()
    };
    assert_eq!(index_progress_fractions(&event), (0.25, 0.0));
    event.phase = "indexing".into();
    event.files_done = 3;
    event.files_total = 6;
    assert_eq!(index_progress_fractions(&event), (1.0, 0.5));
    event.phase = "done".into();
    assert_eq!(index_progress_fractions(&event), (1.0, 1.0));
}

#[test]
fn duration_is_formatted_compactly() {
    assert_eq!(format_duration(0.0), "0s");
    assert_eq!(format_duration(5.0), "5s");
    assert_eq!(format_duration(185.0), "3m05s");
    assert_eq!(format_duration(3785.0), "1h03m05s");
    assert_eq!(format_duration(f64::NAN), "0s");
}

#[test]
fn media_page_parses_change_metadata() {
    let page: MediaPage = serde_json::from_str(
        r#"{
            "total": 1,
            "newCount": 3,
            "deletedCount": 2,
            "checkedAt": "2026-01-01T00:00:00.100Z",
            "items": [{
                "hash": "h",
                "sign": "s",
                "exp": 1,
                "name": "photo",
                "ext": "jpg",
                "type": "image",
                "width": 10,
                "height": 10
            }]
        }"#,
    )
    .unwrap();
    assert_eq!(page.new_count, 3);
    assert_eq!(page.deleted_count, 2);
    assert_eq!(page.checked_at.as_deref(), Some("2026-01-01T00:00:00.100Z"));
}

#[test]
fn query_encoding_escapes_cursor_punctuation() {
    assert_eq!(
        percent_encode("2026-01-01T00:00:00.100Z|7"),
        "2026-01-01T00%3A00%3A00.100Z%7C7"
    );
}

#[test]
fn target_size_clamps_to_slider_limits() {
    let high = TabState::from_session(
        TabSession {
            album: "a".into(),
            target_size: 5000.0,
            ..TabSession::default()
        },
        1,
    );
    assert_eq!(high.target_size, CARD_MAX_SIZE);
    let low = TabState::from_session(
        TabSession {
            album: "a".into(),
            target_size: 10.0,
            ..TabSession::default()
        },
        2,
    );
    assert_eq!(low.target_size, CARD_MIN_SIZE);
}

#[test]
fn loaded_session_windows_are_normalized() {
    let mut windows = vec![
        WindowSession {
            key: "  ".into(),
            active_tab: 9,
            tabs: vec![TabSession {
                album: "  ".into(),
                target_size: -5.0,
                scroll_x: -1.0,
                ..TabSession::default()
            }],
            ..WindowSession::default()
        },
        WindowSession {
            key: "win-1".into(),
            active_tab: 0,
            tabs: vec![TabSession {
                album: "second".into(),
                ..TabSession::default()
            }],
            ..WindowSession::default()
        },
    ];
    let mut active = Some("missing".into());
    normalize_loaded_windows(&mut windows, &mut active, "good");
    assert_eq!(windows[0].key, "win-1");
    assert_ne!(windows[1].key, "win-1");
    assert_eq!(windows[0].tabs[0].album, "good");
    assert_eq!(windows[0].tabs[0].target_size, DEFAULT_TARGET);
    assert_eq!(windows[0].tabs[0].scroll_x, 0.0);
    assert_eq!(windows[0].active_tab, 0);
    assert_eq!(windows[1].tabs[0].album, "second");
    assert_eq!(active.as_deref(), Some(windows[0].key.as_str()));
}
