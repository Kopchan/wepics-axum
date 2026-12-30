use crate::*;

pub(crate) fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    s.process_tab_removals(tx);
    let debug = s.shared.show_debug();
    if s.show_debug != debug {
        s.show_debug = debug;
        changed = true;
    }
    let shared_hidden = s.shared.show_hidden();
    if s.show_hidden != shared_hidden {
        s.show_hidden = shared_hidden;
        s.reset_media(tx);
        changed = true;
    }
    if !s.started && s.cache.is_some() {
        s.started = true;
        if let Some(tx_jobs) = &s.job_tx {
            let _ = tx_jobs.send(Job::AlbumInfo {
                tab_id: s.active_tab_id,
                album: s.album.clone(),
            });
        }
        tx.set_title(s.window_title());
        changed = true;
    }
    if s.started && !s.ratings_loaded {
        if !s.ratings_in_flight {
            s.ratings_in_flight = true;
            if let Some(tx_jobs) = &s.job_tx
                && tx_jobs.send(Job::Ratings).is_err()
            {
                s.ratings_in_flight = false;
            }
        }
    } else if s.started
        && s.ratings_loaded
        && !s.media_loaded
        && !s.page_in_flight
        && s.media_error.is_none()
        && s.items.is_empty()
        && s.next_page == 1
        && s.media_offset.is_none()
    {
        s.request_page(1);
        changed = true;
    }
    if s.started && s.album_syncing && s.items.is_empty() {
        if s.last_sync_poll < 0.0 {
            s.last_sync_poll = now;
        } else if now - s.last_sync_poll >= 2.0 && !s.page_in_flight {
            s.last_sync_poll = now;
            if let Some(tx_jobs) = &s.job_tx {
                let _ = tx_jobs.send(Job::AlbumInfo {
                    tab_id: s.active_tab_id,
                    album: s.album.clone(),
                });
            }
        }
    }
    if s.started
        && !s.index_poll_in_flight
        && (s.last_index_poll < 0.0 || now - s.last_index_poll >= INDEX_POLL_SECS)
    {
        s.last_index_poll = now;
        s.index_poll_in_flight = true;
        if let Some(tx_jobs) = &s.job_tx
            && tx_jobs.send(Job::IndexStatus).is_err()
        {
            s.index_poll_in_flight = false;
        }
    }
    if s.index_check_pending || s.changes_check_again {
        s.maybe_request_changes_check(tx);
    }
    s.maybe_auto_refresh(tx);
    s.check_token_expiry(now, tx);
    let w = s.viewport_w.get();
    let width_changed = (s.layout_width - w).abs() > 0.5;
    let height_changed = (s.layout_height - s.viewport_h.get()).abs() > 0.5;
    let scale_changed = (s.layout_scale - s.scale.get()).abs() > 0.01;
    let items_changed = s.layout_items != s.items.len();
    let mode_changed = s.layout_mode != s.mode;
    let orientation_changed = s.layout_orientation != s.orientation;
    let fit_changed = s.layout_fit != s.fit_mode;
    let target_changed = (s.layout_target - s.target_size).abs() > 0.5;
    if s.cache.is_some()
        && (width_changed
            || height_changed
            || items_changed
            || mode_changed
            || orientation_changed
            || fit_changed
            || scale_changed
            || target_changed)
    {
        let resize_only = (width_changed || height_changed || scale_changed)
            && !items_changed
            && !mode_changed
            && !orientation_changed
            && !fit_changed
            && !target_changed
            && s.started
            && !s.items.is_empty()
            && s.layout_width > 0.0
            && s.layout_height > 0.0
            && s.pending_scroll_restore.is_none();
        let anchor = resize_only.then(|| s.capture_resize_anchor()).flatten();
        s.layout_width = w;
        s.recompute_layout();
        if let Some(anchor) = anchor {
            s.apply_resize_anchor(anchor, tx);
        }
        changed = true;
    }
    if let Some((sx, sy)) = s.pending_scroll_restore
        && s.started
        && !s.items.is_empty()
        && s.layout_items == s.items.len()
        && s.layout_width > 0.0
    {
        tx.scroll_to_instant("scroll", sx, sy);
        s.pending_scroll_restore = None;
        changed = true;
    }
    let vh = s.viewport_h.get();
    let vw = s.viewport_w.get();
    let scroll_y = s.scroll_y.get().max(0.0);
    let scroll_x = s.scroll_x.get().max(0.0);
    let near_end = if s.is_horizontal() {
        scroll_x + vw * 2.5 >= s.content_width()
    } else {
        scroll_y + vh * 2.5 >= s.content_height()
    };
    let max_page = if s.total > 0 {
        ((s.total as u64 + u64::from(PAGE_LIMIT) - 1) / u64::from(PAGE_LIMIT)) as u32
    } else {
        0
    };
    if s.started
        && !s.page_in_flight
        && s.items.len() < s.total as usize
        && s.next_page <= max_page
        && (s.items.is_empty() || near_end)
    {
        let next = s.next_page;
        s.request_page(next);
    }
    s.request_visible_thumbs();
    s.evict_offscreen_images();
    if s.manage_videos() {
        changed = true;
    }
    s.monitor_video_playback();
    if !s.videos.is_empty() && now - s.last_video_health_report > 2.0 {
        s.last_video_health_report = now;
        let fps = s.fps.lock().ok().and_then(|meter| meter.active_fps());
        tracing::debug!(
            target: "transcode",
            videos = s.videos.len(),
            ?fps,
            "video playback health"
        );
        if let Some(fps) = fps
            && fps < 24.0
        {
            tracing::warn!(
                target: "transcode",
                fps,
                videos = s.videos.len(),
                "low render frame rate with active videos"
            );
        }
    }
    let resolved: Vec<(String, Option<u64>, Option<String>)> = s
        .thumb_stats
        .iter()
        .filter(|(_, stat)| stat.decode_ms.is_none() && stat.error.is_none())
        .filter_map(|(key, stat)| {
            let img = s.images.get(key)?;
            if img.is_ready() {
                Some((
                    key.clone(),
                    Some(
                        stat.load_started
                            .map(|start| start.elapsed().as_millis() as u64)
                            .unwrap_or(0),
                    ),
                    None,
                ))
            } else {
                img.error()
                    .map(|err| (key.clone(), None, Some(format!("{err:?}"))))
            }
        })
        .collect();
    for (key, decode_ms, error) in resolved {
        if let Some(stat) = s.thumb_stats.get_mut(&key) {
            if decode_ms.is_some() {
                stat.decode_ms = decode_ms;
            }
            if error.is_some() {
                stat.error = error;
            }
        }
        changed = true;
    }
    let tone_updates: Vec<(String, ThumbCorners)> = s
        .images
        .iter()
        .filter(|(key, img)| img.is_ready() && !s.thumb_tone.contains_key(*key))
        .filter_map(|(key, img)| thumbnail_corners_light(img).map(|tone| (key.clone(), tone)))
        .collect();
    for (key, tone) in tone_updates {
        s.thumb_tone.insert(key, tone);
        changed = true;
    }
    if let Some(key) = s.hovered_media_date.clone()
        && (s.media_menu.is_some() || !s.items.iter().any(|item| item.key(&s.album) == key))
    {
        s.hovered_media_date = None;
        changed = true;
    }
    let ready = s.images.values().filter(|img| img.is_ready()).count();
    let errors = s
        .images
        .values()
        .filter(|img| img.error().is_some())
        .count();
    let pending = s
        .images
        .values()
        .filter(|img| !img.is_ready() && img.error().is_none())
        .count();
    if ready != s.ready_count {
        s.ready_count = ready;
        changed = true;
    }
    if pending > 0 {
        if now - s.last_report > 2.0 {
            s.last_report = now;
            tracing::debug!(
                target: "thumbnail",
                total = s.images.len(),
                ready,
                pending,
                errors,
                "image cache"
            );
        }
        tx.wake_after(Duration::from_millis(50));
    }
    if s.show_debug && !s.videos.is_empty() {
        if now - s.last_video_tick > 0.4 {
            s.last_video_tick = now;
            changed = true;
        }
        tx.wake_after(Duration::from_millis(400));
    }
    if now - s.last_fps_tick > 0.5 {
        s.last_fps_tick = now;
        changed = true;
    }
    if let Some(until) = s.breadcrumb_reveal_until
        && Instant::now() >= until
    {
        s.breadcrumb_reveal_until = None;
        changed = true;
    }
    if s.session_dirty {
        s.save_active_tab_meta();
        s.sync_window_session();
        s.session_dirty = false;
    }
    if s.started && !s.index_active.is_empty() {
        tx.wake_after(Duration::from_millis(250));
    }
    if !s.card_size_edit.focused {
        let expected = format!("{:.0}", s.target_size);
        if s.card_size_edit.text != expected {
            s.card_size_edit.text = expected;
            s.card_size_edit.set_caret(s.card_size_edit.text.len());
            changed = true;
        }
    }
    s.shared.flush_session(false);
    tx.wake_after(Duration::from_millis(500));
    if changed && !s.items.is_empty() {
        tx.instant();
    }
    changed
}
