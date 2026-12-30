use crate::*;

pub(crate) fn spawn_workers(
    connection: AppConnection,
    handle: AppHandle<AppState>,
) -> crossbeam_channel::Sender<Job> {
    let (tx, rx) = crossbeam_channel::unbounded::<Job>();
    for _ in 0..WORKERS {
        let rx = rx.clone();
        let backend = connection.backend.clone();
        let handle = handle.clone();
        std::thread::spawn(move || {
            let agent = match &backend {
                Backend::Remote { insecure, .. } => Some(build_agent(*insecure)),
                Backend::Local { .. } => None,
            };
            while let Ok(job) = rx.recv() {
                match job {
                    Job::AlbumInfo { tab_id, album } => {
                        let fetched = fetch_fetched_album(&backend, agent.as_ref(), &album);
                        match fetched {
                            Ok(meta) => {
                                if backend.is_local() {
                                    tracing::debug!(
                                        target: "ipc",
                                        album = %album,
                                        display = %meta.display,
                                        breadcrumbs = meta.breadcrumbs.len(),
                                        "album info loaded"
                                    );
                                } else {
                                    tracing::debug!(
                                        target: "http",
                                        album = %album,
                                        display = %meta.display,
                                        breadcrumbs = meta.breadcrumbs.len(),
                                        "album info loaded"
                                    );
                                }
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.album != album {
                                        return;
                                    }
                                    if s.apply_album_info(&album, meta) {
                                        s.save_active_tab_meta();
                                        s.sync_window_session();
                                        tx.set_title(s.window_title());
                                        tx.instant();
                                    }
                                });
                            }
                            Err(err) => {
                                if backend.is_local() {
                                    tracing::error!(
                                        target: "ipc",
                                        album = %album,
                                        error = %err,
                                        "album info failed"
                                    );
                                } else {
                                    tracing::error!(
                                        target: "http",
                                        album = %album,
                                        error = %err,
                                        "album info failed"
                                    );
                                }
                            }
                        }
                    }
                    Job::Page {
                        tab_id,
                        epoch,
                        album,
                        page,
                        query,
                    } => {
                        let fetched = load_media_page(
                            &backend,
                            agent.as_ref(),
                            &album,
                            page,
                            PAGE_LIMIT.to_string().as_str(),
                            &query,
                            None,
                            None,
                        );
                        match fetched {
                            Ok(resp) => {
                                if backend.is_local() {
                                    tracing::info!(
                                        target: "ipc",
                                        album = %album,
                                        page,
                                        total = resp.total,
                                        items = resp.items.len(),
                                        "media page loaded"
                                    );
                                } else {
                                    tracing::info!(
                                        target: "http",
                                        album = %album,
                                        page,
                                        total = resp.total,
                                        items = resp.items.len(),
                                        "media page loaded"
                                    );
                                }
                                let album = album.clone();
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.media_epoch != epoch {
                                        return;
                                    }
                                    s.apply_page(&album, &query, page, resp);
                                    tx.instant();
                                });
                            }
                            Err(err) => {
                                if backend.is_local() {
                                    tracing::error!(
                                        target: "ipc",
                                        album = %album,
                                        page,
                                        error = %err,
                                        "media page failed"
                                    );
                                } else {
                                    tracing::error!(
                                        target: "http",
                                        album = %album,
                                        page,
                                        error = %err,
                                        "media page failed"
                                    );
                                }
                                let msg = err.clone();
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.media_epoch != epoch {
                                        return;
                                    }
                                    s.set_failed_page(&album, &query, page, &msg);
                                    tx.instant();
                                });
                            }
                        }
                    }
                    Job::OpenMediaWith {
                        sign_album,
                        media_hash,
                        path_hint,
                    } => {
                        if let Some(path) =
                            resolve_local_media_path(&backend, path_hint, &sign_album, &media_hash)
                        {
                            #[cfg(target_os = "windows")]
                            {
                                if let Err(err) = open_media_with_system_dialog(&path) {
                                    tracing::warn!(
                                        target: "core",
                                        path = %path.display(),
                                        error = %err,
                                        "open media with failed"
                                    );
                                    handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                        s.status = format!("Open with failed: {err}");
                                        tx.instant();
                                    });
                                }
                            }
                            #[cfg(not(target_os = "windows"))]
                            {
                                let _ = &path;
                            }
                        } else {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                "cannot resolve media path for open with"
                            );
                        }
                    }
                    Job::CopyMediaFile {
                        sign_album,
                        media_hash,
                        path_hint,
                    } => {
                        let Some(path) =
                            resolve_local_media_path(&backend, path_hint, &sign_album, &media_hash)
                        else {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                "cannot resolve media path for clipboard"
                            );
                            continue;
                        };
                        let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                        if size > MAX_CLIPBOARD_FILE_BYTES as u64 {
                            tracing::warn!(
                                target: "core",
                                path = %path.display(),
                                size,
                                "media file is larger than 50 MiB"
                            );
                            handle.update(|s: &mut AppState, tx: &mut Tx| {
                                s.status = "File is larger than 50 MiB".to_string();
                                tx.instant();
                            });
                            continue;
                        }
                        handle.update(move |_s: &mut AppState, tx: &mut Tx| {
                            tx.copy_rich(ClipboardContent::default().with_files([path]));
                            tx.instant();
                        });
                    }
                    Job::CopyMediaPath {
                        sign_album,
                        media_hash,
                        path_hint,
                    } => {
                        let Some(path) =
                            resolve_local_media_path(&backend, path_hint, &sign_album, &media_hash)
                        else {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                "cannot resolve media path to copy"
                            );
                            continue;
                        };
                        handle.update(move |_s: &mut AppState, tx: &mut Tx| {
                            tx.copy(path.to_string_lossy().into_owned());
                            tx.instant();
                        });
                    }
                    Job::MediaMenu {
                        tab_id,
                        epoch,
                        menu_id,
                        seq,
                        sign_album,
                        media_hash,
                    } => {
                        let result =
                            fetch_media_menu(&backend, agent.as_ref(), &sign_album, &media_hash);
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                error = %err,
                                "media menu load failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            if s.active_tab_id == tab_id && s.media_epoch == epoch {
                                s.apply_media_menu_result(menu_id, seq, result, None, tx);
                            }
                        });
                    }
                    Job::MediaTagSet {
                        tab_id,
                        epoch,
                        menu_id,
                        seq,
                        sign_album,
                        media_hash,
                        tag,
                        attached,
                    } => {
                        let recent_tag = attached.then(|| tag.clone());
                        let result = fetch_media_tag_set(
                            &backend,
                            agent.as_ref(),
                            &sign_album,
                            &media_hash,
                            &tag,
                            attached,
                        );
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                tag = %tag,
                                error = %err,
                                "media tag update failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            if s.active_tab_id == tab_id && s.media_epoch == epoch {
                                s.apply_media_menu_result(menu_id, seq, result, recent_tag, tx);
                            }
                        });
                    }
                    Job::MediaUpdate {
                        tab_id,
                        epoch,
                        sign_album,
                        media_hash,
                        item_key,
                        hidden,
                        rating_level,
                    } => {
                        let result = fetch_media_update(
                            &backend,
                            agent.as_ref(),
                            &sign_album,
                            &media_hash,
                            hidden,
                            rating_level,
                        );
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "core",
                                album = %sign_album,
                                media = %media_hash,
                                error = %err,
                                "media update failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.apply_media_update(tab_id, epoch, item_key, result, tx);
                        });
                    }
                    Job::OpenMedia {
                        sign_album,
                        media_hash,
                        sign,
                        exp,
                        path_hint,
                    } => match &backend {
                        Backend::Local { endpoint } => {
                            let path = path_hint.filter(|path| path.is_file()).or_else(|| {
                                ipc_call::<wepics_protocol::FilePathInfo>(
                                    endpoint,
                                    wepics_protocol::Method::FilePath {
                                        album: sign_album.clone(),
                                        media: media_hash.clone(),
                                    },
                                )
                                .ok()
                                .map(|info| PathBuf::from(info.path))
                            });
                            match path {
                                Some(path) => {
                                    #[cfg(target_os = "windows")]
                                    {
                                        if let Err(err) = open_media_with_system(&path) {
                                            tracing::warn!(
                                                target: "core",
                                                path = %path.display(),
                                                error = %err,
                                                "open media failed"
                                            );
                                        }
                                    }
                                    #[cfg(not(target_os = "windows"))]
                                    {
                                        handle.update(move |_s: &mut AppState, tx: &mut Tx| {
                                            if let Err(err) = tx.open_path(&path) {
                                                tracing::warn!(
                                                    target: "core",
                                                    path = %path.display(),
                                                    error = %err,
                                                    "open media failed"
                                                );
                                            }
                                        });
                                    }
                                }
                                None => {
                                    tracing::warn!(
                                        target: "ipc",
                                        album = %sign_album,
                                        media = %media_hash,
                                        "cannot resolve media file path"
                                    );
                                }
                            }
                        }
                        Backend::Remote { base, .. } => {
                            let url = format!(
                                "{base}/file/v1/{sign_album}/{media_hash}?sign={sign}&exp={exp}"
                            );
                            handle.update(move |_s: &mut AppState, tx: &mut Tx| {
                                if let Err(err) = tx.open_url(&url) {
                                    tracing::warn!(
                                        target: "http",
                                        url = %url,
                                        error = %err,
                                        "open media url failed"
                                    );
                                }
                            });
                        }
                    },
                    Job::VideoEstimate {
                        tab_id,
                        epoch,
                        album,
                        play_key,
                        sign_album,
                        media_hash,
                        spec,
                    } => {
                        let result = fetch_transcode_info(
                            &backend,
                            agent.as_ref(),
                            &sign_album,
                            &media_hash,
                            &spec,
                        );
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "transcode",
                                %play_key,
                                album = %sign_album,
                                media = %media_hash,
                                spec = %spec,
                                error = %err,
                                "video preview estimate failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            if s.active_tab_id != tab_id
                                || s.media_epoch != epoch
                                || s.album != album
                            {
                                return;
                            }
                            if !matches!(
                                s.video_estimates.get(&play_key),
                                Some(VideoEstimateState::Pending)
                            ) {
                                return;
                            }
                            let state = match result {
                                Ok(info) => VideoEstimateState::Ready(info),
                                Err(_) => VideoEstimateState::Failed,
                            };
                            s.video_estimates.insert(play_key, state);
                            tx.instant();
                        });
                    }
                    Job::VideoOriginalPath {
                        tab_id,
                        epoch,
                        album,
                        play_key,
                        sign_album,
                        media_hash,
                        path_hint,
                    } => {
                        let result =
                            resolve_local_media_path(&backend, path_hint, &sign_album, &media_hash)
                                .ok_or_else(|| "original media path is unavailable".to_string());
                        if let Err(err) = &result {
                            tracing::warn!(
                                target: "transcode",
                                %play_key,
                                album = %sign_album,
                                media = %media_hash,
                                error = %err,
                                "original video path failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            if s.active_tab_id != tab_id
                                || s.media_epoch != epoch
                                || s.album != album
                            {
                                return;
                            }
                            if !matches!(
                                s.video_original_paths.get(&play_key),
                                Some(VideoOriginalState::Pending)
                            ) {
                                return;
                            }
                            let state = match result {
                                Ok(path) => VideoOriginalState::Ready(path),
                                Err(err) => VideoOriginalState::Failed(err),
                            };
                            s.video_original_paths.insert(play_key, state);
                            tx.instant();
                        });
                    }
                    Job::Thumb {
                        tab_id,
                        album,
                        key,
                        url,
                        sent_at,
                        sign_album,
                        media_hash,
                        spec,
                    } => {
                        let via = if backend.is_local() { "fs" } else { "http" };
                        let fetched: Result<Vec<u8>, ThumbFetchError> = match &backend {
                            Backend::Local { endpoint } => {
                                ipc_call::<wepics_protocol::ThumbPathInfo>(
                                    endpoint,
                                    wepics_protocol::Method::ThumbPath {
                                        album: sign_album,
                                        media: media_hash,
                                        spec,
                                    },
                                )
                                .and_then(|info| {
                                    std::fs::read(&info.path).map_err(|err| {
                                        format!("read thumbnail `{}`: {err}", info.path)
                                    })
                                })
                                .map_err(ThumbFetchError::Other)
                            }
                            Backend::Remote { .. } => {
                                fetch_bytes(agent.as_ref().expect("remote HTTP agent"), &url)
                            }
                        };
                        match fetched {
                            Ok(bytes) => {
                                let fetch_ms =
                                    sent_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
                                let bytes_len = bytes.len() as u64;
                                tracing::debug!(
                                    target: "thumbnail",
                                    key = %key,
                                    via,
                                    bytes = bytes_len,
                                    ms = fetch_ms,
                                    "thumbnail ready"
                                );
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.album != album {
                                        return;
                                    }
                                    if let Some(stat) = s.thumb_stats.get_mut(&key) {
                                        stat.server_ms = Some(fetch_ms);
                                        stat.bytes = Some(bytes_len);
                                        stat.load_started = Some(Instant::now());
                                        stat.via = Some(via);
                                    }
                                    if let Some(cache) = &s.cache {
                                        let data: Arc<[u8]> = bytes.into();
                                        let image = cache.load(data);
                                        s.thumb_tone.remove(&key);
                                        s.images.insert(key, image);
                                        tx.instant();
                                    }
                                });
                            }
                            Err(err) => {
                                let link_expired = err.link_expired();
                                let msg = err.message().to_string();
                                if link_expired {
                                    tracing::warn!(
                                        target: "thumbnail",
                                        key = %key,
                                        via,
                                        error = %msg,
                                        "thumbnail link expired; refreshing media pages"
                                    );
                                } else {
                                    tracing::error!(
                                        target: "thumbnail",
                                        key = %key,
                                        via,
                                        error = %msg,
                                        "thumbnail failed"
                                    );
                                }
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id == tab_id && s.album == album {
                                        if let Some(stat) = s.thumb_stats.get_mut(&key) {
                                            stat.error = Some(msg);
                                            stat.via = Some(via);
                                        }
                                        s.failed_images.insert(key);
                                        if link_expired {
                                            s.request_refresh_all(tx, RefreshReason::LinkExpired);
                                        }
                                        tx.instant();
                                    }
                                });
                            }
                        }
                    }
                    Job::AlbumResolve { tab_id, seq, query } => {
                        let result = fetch_album_lookup(&backend, agent.as_ref(), &query);
                        if let Err(err) = &result {
                            tracing::debug!(
                                target: "core",
                                query = %query,
                                error = %err,
                                "album lookup failed"
                            );
                        }
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.apply_filter_album_lookup(tab_id, seq, result, tx);
                        });
                    }
                    Job::Ratings => {
                        let fetched = fetch_ratings(&backend, agent.as_ref());
                        match fetched {
                            Ok(ratings) => {
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    s.apply_ratings(ratings, tx);
                                });
                            }
                            Err(err) => {
                                tracing::warn!(
                                    target: "core",
                                    error = %err,
                                    "age ratings load failed"
                                );
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    s.fail_ratings(tx);
                                });
                            }
                        }
                    }
                    Job::IndexStatus => {
                        let fetched = fetch_index_status(&backend, agent.as_ref());
                        match fetched {
                            Ok(status) => {
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    s.apply_index_status(status, tx);
                                });
                            }
                            Err(err) => {
                                tracing::debug!(
                                    target: "core",
                                    error = %err,
                                    "index status poll failed"
                                );
                                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                    s.index_poll_in_flight = false;
                                });
                            }
                        }
                    }
                    Job::TriggerIndex { album, nested } => {
                        let result = trigger_index(&backend, agent.as_ref(), &album, nested);
                        match &result {
                            Ok(()) => {
                                tracing::info!(
                                    target: "core",
                                    album = %album,
                                    nested,
                                    "index refresh requested"
                                );
                            }
                            Err(err) => {
                                tracing::warn!(
                                    target: "core",
                                    album = %album,
                                    nested,
                                    error = %err,
                                    "index refresh request failed"
                                );
                            }
                        }
                        let album = album.clone();
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.apply_index_trigger_result(&album, result, tx);
                        });
                    }
                    Job::CheckMediaChanges {
                        tab_id,
                        epoch,
                        album,
                        offset,
                        query,
                    } => {
                        let limit = "1".to_string();
                        let fetched = load_media_page(
                            &backend,
                            agent.as_ref(),
                            &album,
                            1,
                            &limit,
                            &query,
                            None,
                            Some(offset.as_str()),
                        );
                        match fetched {
                            Ok(page) => {
                                let new_count = page.new_count;
                                let deleted_count = page.deleted_count;
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.media_epoch != epoch {
                                        return;
                                    }
                                    s.apply_media_changes(
                                        &album,
                                        &query,
                                        &offset,
                                        new_count,
                                        deleted_count,
                                        tx,
                                    );
                                });
                            }
                            Err(err) => {
                                tracing::debug!(
                                    target: "core",
                                    album = %album,
                                    error = %err,
                                    "media changes check failed"
                                );
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id || s.media_epoch != epoch {
                                        return;
                                    }
                                    s.fail_changes_check(&album, &query, tx);
                                });
                            }
                        }
                    }
                    Job::RefreshAll {
                        tab_id,
                        epoch,
                        album,
                        pages,
                        query,
                        reason,
                    } => {
                        let mut items = Vec::new();
                        let mut total = 0_i64;
                        let mut checked_at = None;
                        let mut failure = None;
                        let limit = PAGE_LIMIT.to_string();
                        for page in 1..=pages.max(1) {
                            match load_media_page(
                                &backend,
                                agent.as_ref(),
                                &album,
                                page,
                                &limit,
                                &query,
                                None,
                                None,
                            ) {
                                Ok(resp) => {
                                    total = resp.total;
                                    if checked_at.is_none() {
                                        checked_at = resp.checked_at.clone();
                                    }
                                    items.extend(resp.items);
                                }
                                Err(err) => {
                                    failure = Some(err);
                                    break;
                                }
                            }
                        }
                        match failure {
                            Some(err) => {
                                tracing::warn!(
                                    target: "core",
                                    album = %album,
                                    pages,
                                    error = %err,
                                    "media refresh failed"
                                );
                                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                    if s.active_tab_id != tab_id
                                        || s.media_epoch != epoch
                                    {
                                        return;
                                    }
                                    s.fail_refresh(&album, &query, reason);
                                });
                            }
                            None => {
                                let refreshed = RefreshedMedia {
                                    items,
                                    total,
                                    checked_at,
                                };
                                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                                    if s.active_tab_id != tab_id
                                        || s.media_epoch != epoch
                                    {
                                        return;
                                    }
                                    s.apply_refreshed_media(
                                        &album, &query, pages, reason, refreshed, tx,
                                    );
                                });
                            }
                        }
                    }
                }
            }
        });
    }
    tx
}


pub(crate) fn spawn_video_worker(connection: AppConnection, handle: AppHandle<AppState>, queue: VideoQueue) {
    let Backend::Local { endpoint } = connection.backend else {
        return;
    };
    // The server's TranscodeHub runs at most two FFmpeg jobs at once; two
    // workers keep both slots busy without piling unbounded requests on it.
    const VIDEO_WORKERS: usize = 2;
    for _ in 0..VIDEO_WORKERS {
        let endpoint = endpoint.clone();
        let handle = handle.clone();
        let queue = queue.clone();
        std::thread::spawn(move || {
            loop {
                let job = queue.next_job();
                let cancel = wepics_protocol::CancelHandle::new();
                if !queue.register_cancel(&job, cancel.clone()) {
                    queue.finish_job(&job.key);
                    continue;
                }

                let result = ipc_call_cancellable::<wepics_protocol::TranscodePathInfo>(
                    &endpoint,
                    wepics_protocol::Method::TranscodePath {
                        album: job.sign_album.clone(),
                        media: job.media_hash.clone(),
                        spec: job.spec.clone(),
                    },
                    &cancel,
                )
                .and_then(|info| {
                    let path = PathBuf::from(&info.path);
                    let meta = std::fs::metadata(&path).map_err(|err| {
                        format!(
                            "transcoded preview `{}` is unavailable: {err}",
                            path.display()
                        )
                    })?;
                    if meta.len() == 0 {
                        return Err(format!("transcoded preview `{}` is empty", path.display()));
                    }
                    Ok(info.path)
                });
                queue.finish_job(&job.key);

                let cancelled = result
                    .as_ref()
                    .err()
                    .is_some_and(|err| err.contains("cancelled"));
                match &result {
                    Ok(path) => {
                        tracing::info!(
                            target: "transcode",
                            key = %job.key,
                            %path,
                            "video transcode ready"
                        );
                    }
                    Err(err) if cancelled => {
                        tracing::debug!(
                            target: "transcode",
                            key = %job.key,
                            "video transcode cancelled"
                        );
                    }
                    Err(err) => {
                        tracing::error!(
                            target: "transcode",
                            key = %job.key,
                            error = %err,
                            "video transcode failed"
                        );
                    }
                }

                let key = job.key.clone();
                let item_key = job.item_key.clone();
                let context_album = job.context_album.clone();
                let tab_id = job.tab_id;
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    if s.active_tab_id != tab_id
                        || s.album != context_album
                        || !s.video_queue.is_desired(&context_album, &key)
                    {
                        return;
                    }
                    match result {
                        Ok(path) => {
                            s.video_ready.insert(key, path);
                        }
                        Err(err) if !err.contains("cancelled") => {
                            s.video_failed.insert(item_key);
                        }
                        Err(_) => return,
                    }
                    tx.instant();
                });
            }
        });
    }
}


pub(crate) fn fetch_fetched_album(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
) -> Result<FetchedAlbum, String> {
    let root = match backend {
        Backend::Local { endpoint } => ipc_call::<AlbumNode>(
            endpoint,
            wepics_protocol::Method::AlbumGet {
                hash: album.to_string(),
                params: wepics_protocol::AlbumParams {
                    ancests: Some("1".to_string()),
                    alimit: Some("1".to_string()),
                    mlimit: Some("0".to_string()),
                    ..wepics_protocol::AlbumParams::default()
                },
            },
        )?,
        Backend::Remote { base, .. } => {
            let url = format!("{base}/api/v1/album/{album}?ancests=1&alimit=1&mlimit=0");
            fetch_album_node(agent.expect("remote HTTP agent"), &url)?
        }
    };
    let mut hashes: Vec<String> = root
        .ancestors
        .iter()
        .flatten()
        .map(|node| node.hash.clone())
        .collect();
    hashes.push(root.hash.clone());
    let mut children_by_hash: HashMap<String, Vec<AlbumNode>> = HashMap::new();
    for hash in hashes {
        if hash.trim().is_empty() {
            continue;
        }
        let fetched = match backend {
            Backend::Local { endpoint } => ipc_call::<AlbumChildrenPage>(
                endpoint,
                wepics_protocol::Method::AlbumChildren {
                    hash: hash.clone(),
                    params: wepics_protocol::AlbumParams {
                        alimit: Some("0".to_string()),
                        limit: Some("*".to_string()),
                        ..wepics_protocol::AlbumParams::default()
                    },
                },
            )
            .map(|page| page.items),
            Backend::Remote { base, .. } => {
                let url = format!("{base}/api/v1/album/{hash}/childs?limit=*&alimit=0");
                fetch_album_children(agent.expect("remote HTTP agent"), &url).map(|page| page.items)
            }
        };
        match fetched {
            Ok(items) => {
                children_by_hash.insert(hash, items);
            }
            Err(err) => {
                if backend.is_local() {
                    tracing::warn!(
                        target: "ipc",
                        album = %hash,
                        error = %err,
                        "album children failed"
                    );
                } else {
                    tracing::warn!(
                        target: "http",
                        album = %hash,
                        error = %err,
                        "album children failed"
                    );
                }
            }
        }
    }
    Ok(build_fetched_album(root, &children_by_hash))
}


pub(crate) fn fetch_album_node(agent: &ureq::Agent, url: &str) -> Result<AlbumNode, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut body = resp.into_reader();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut body, &mut text).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}


pub(crate) fn fetch_album_children(agent: &ureq::Agent, url: &str) -> Result<AlbumChildrenPage, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut body = resp.into_reader();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut body, &mut text).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}


pub(crate) fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}


pub(crate) fn resolve_local_media_path(
    backend: &Backend,
    path_hint: Option<PathBuf>,
    sign_album: &str,
    media_hash: &str,
) -> Option<PathBuf> {
    if let Some(path) = path_hint.filter(|path| path.is_file()) {
        return Some(path);
    }
    match backend {
        Backend::Local { endpoint } => ipc_call::<wepics_protocol::FilePathInfo>(
            endpoint,
            wepics_protocol::Method::FilePath {
                album: sign_album.to_string(),
                media: media_hash.to_string(),
            },
        )
        .ok()
        .map(|info| PathBuf::from(info.path))
        .filter(|path| path.is_file()),
        Backend::Remote { .. } => None,
    }
}


pub(crate) fn fetch_json_url<T>(agent: &ureq::Agent, url: &str) -> Result<T, String>
where
    T: for<'de> Deserialize<'de>,
{
    let resp = agent.get(url).call().map_err(|err| err.to_string())?;
    let mut body = resp.into_reader();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut body, &mut text).map_err(|err| err.to_string())?;
    serde_json::from_str(&text).map_err(|err| err.to_string())
}


pub(crate) fn fetch_transcode_info(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    media: &str,
    spec: &str,
) -> Result<TranscodeEstimateInfo, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<TranscodeEstimateInfo>(
            endpoint,
            wepics_protocol::Method::TranscodeInfo {
                album: album.to_string(),
                media: media.to_string(),
                spec: spec.to_string(),
            },
        ),
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            fetch_json_url(
                agent,
                &format!(
                    "{base}/api/v1/album/{album}/media/{media}/transcode?spec={}",
                    percent_encode(spec)
                ),
            )
        }
    }
}


pub(crate) fn fetch_media_menu(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    media: &str,
) -> Result<MediaMenuInfo, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<MediaMenuInfo>(
            endpoint,
            wepics_protocol::Method::MediaMenu {
                album: album.to_string(),
                media: media.to_string(),
            },
        ),
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            let attached_tags: Vec<TagInfo> = fetch_json_url(
                agent,
                &format!("{base}/api/v1/album/{album}/media/{media}/tags"),
            )?;
            let tags: Vec<TagInfo> = fetch_json_url(
                agent,
                &format!("{base}/api/v1/tags?limit={MEDIA_TAG_LIMIT}"),
            )?;
            let ratings: Vec<RatingInfo> =
                fetch_json_url(agent, &format!("{base}/api/v1/setups/ratings"))?;
            Ok(MediaMenuInfo {
                attached: attached_tags.into_iter().map(|tag| tag.name).collect(),
                tags,
                ratings,
            })
        }
    }
}


pub(crate) fn fetch_media_tag_set(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    media: &str,
    tag: &str,
    attached: bool,
) -> Result<MediaMenuInfo, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<MediaMenuInfo>(
            endpoint,
            wepics_protocol::Method::MediaTagSet {
                album: album.to_string(),
                media: media.to_string(),
                tag: tag.to_string(),
                attached,
            },
        ),
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            let method = if attached { "POST" } else { "DELETE" };
            let url = format!(
                "{base}/api/v1/album/{album}/media/{media}/tag?tag={}",
                percent_encode(tag)
            );
            let resp = agent
                .request(method, &url)
                .call()
                .map_err(|err| err.to_string())?;
            let mut body = String::new();
            let _ = std::io::Read::read_to_string(&mut resp.into_reader(), &mut body);
            fetch_media_menu(backend, Some(agent), album, media)
        }
    }
}


pub(crate) fn fetch_media_update(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    media: &str,
    hidden: Option<bool>,
    rating_level: Option<Option<i64>>,
) -> Result<MediaItem, String> {
    match backend {
        Backend::Local { endpoint } => {
            let (level, clear_rating) = match rating_level {
                Some(Some(level)) => (Some(level), false),
                Some(None) => (None, true),
                None => (None, false),
            };
            ipc_call::<MediaItem>(
                endpoint,
                wepics_protocol::Method::MediaUpdate {
                    album: album.to_string(),
                    media: media.to_string(),
                    hidden,
                    rating_level: level,
                    clear_rating,
                },
            )
        }
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            let mut body = serde_json::Map::new();
            if let Some(hidden) = hidden {
                body.insert("hidden".to_string(), serde_json::json!(hidden));
            }
            match rating_level {
                Some(level) => {
                    body.insert("ratingLevel".to_string(), serde_json::json!(level));
                }
                None => {}
            }
            let url = format!("{base}/api/v1/album/{album}/media/{media}");
            let resp = agent
                .request("PATCH", &url)
                .set("Content-Type", "application/json")
                .send_string(&serde_json::Value::Object(body).to_string())
                .map_err(|err| err.to_string())?;
            let mut text = String::new();
            std::io::Read::read_to_string(&mut resp.into_reader(), &mut text)
                .map_err(|err| err.to_string())?;
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
    }
}


#[allow(clippy::too_many_arguments)]
pub(crate) fn load_media_page(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    page: u32,
    limit: &str,
    query: &MediaQuerySpec,
    created_after: Option<&str>,
    offset: Option<&str>,
) -> Result<MediaPage, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<MediaPage>(
            endpoint,
            wepics_protocol::Method::AlbumMedia {
                hash: album.to_string(),
                params: wepics_protocol::MediaParams {
                    page: Some(page),
                    limit: Some(limit.to_string()),
                    sort: (!query.sort.is_empty()).then(|| query.sort.clone()),
                    media_type: query.media_type.clone(),
                    filter: query.filter.clone(),
                    exclude: query.exclude.clone(),
                    nest: Some(if query.nested { "1" } else { "0" }.to_string()),
                    created_after: created_after.map(str::to_string),
                    offset: offset.map(str::to_string),
                    show_hidden: query.show_hidden.then(|| "1".to_string()),
                    ..wepics_protocol::MediaParams::default()
                },
            },
        ),
        Backend::Remote { base, .. } => {
            let mut url = format!(
                "{base}/api/v1/album/{album}/media?nest={}&page={page}&limit={limit}",
                if query.nested { 1 } else { 0 }
            );
            if query.show_hidden {
                url.push_str("&show_hidden=1");
            }
            if !query.sort.is_empty() {
                url.push_str("&sort=");
                url.push_str(&percent_encode(&query.sort));
            }
            if let Some(media_type) = query.media_type.as_deref() {
                url.push_str("&type=");
                url.push_str(&percent_encode(media_type));
            }
            if let Some(filter) = query.filter.as_deref() {
                url.push_str("&filter=");
                url.push_str(&percent_encode(filter));
            }
            if let Some(exclude) = query.exclude.as_deref() {
                url.push_str("&exclude=");
                url.push_str(&percent_encode(exclude));
            }
            if let Some(cursor) = created_after {
                url.push_str("&created_after=");
                url.push_str(&percent_encode(cursor));
            }
            if let Some(offset) = offset {
                url.push_str("&offset=");
                url.push_str(&percent_encode(offset));
            }
            let resp = agent
                .expect("remote HTTP agent")
                .get(&url)
                .call()
                .map_err(|err| err.to_string())?;
            let mut body = resp.into_reader();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut body, &mut text).map_err(|err| err.to_string())?;
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
    }
}


pub(crate) fn fetch_album_lookup(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    query: &str,
) -> Result<AlbumLookupInfo, String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<AlbumLookupInfo>(
            endpoint,
            wepics_protocol::Method::AlbumResolve {
                query: query.to_string(),
            },
        ),
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            fetch_json_url(
                agent,
                &format!(
                    "{base}/api/v1/albums/resolve?query={}",
                    percent_encode(query)
                ),
            )
        }
    }
}


pub(crate) fn fetch_ratings(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
) -> Result<Vec<RatingInfo>, String> {
    match backend {
        Backend::Local { endpoint } => {
            ipc_call::<Vec<RatingInfo>>(endpoint, wepics_protocol::Method::Ratings)
        }
        Backend::Remote { base, .. } => {
            let agent = agent.expect("remote HTTP agent");
            fetch_json_url(agent, &format!("{base}/api/v1/setups/ratings"))
        }
    }
}


pub(crate) fn fetch_index_status(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
) -> Result<IndexStatus, String> {
    match backend {
        Backend::Local { endpoint } => {
            ipc_call::<IndexStatus>(endpoint, wepics_protocol::Method::IndexStatus)
        }
        Backend::Remote { base, .. } => {
            let url = format!("{base}/api/v1/index/status");
            let resp = agent
                .expect("remote HTTP agent")
                .get(&url)
                .call()
                .map_err(|err| err.to_string())?;
            let mut body = resp.into_reader();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut body, &mut text).map_err(|err| err.to_string())?;
            serde_json::from_str(&text).map_err(|err| err.to_string())
        }
    }
}


pub(crate) fn trigger_index(
    backend: &Backend,
    agent: Option<&ureq::Agent>,
    album: &str,
    nested: bool,
) -> Result<(), String> {
    match backend {
        Backend::Local { endpoint } => ipc_call::<serde_json::Value>(
            endpoint,
            wepics_protocol::Method::IndexStart {
                hash: album.to_string(),
                nested,
                force: true,
            },
        )
        .map(|_| ()),
        Backend::Remote { base, .. } => {
            let url = format!(
                "{base}/api/v1/album/{album}/index?force=1&nested={}",
                if nested { 1 } else { 0 }
            );
            let resp = agent
                .expect("remote HTTP agent")
                .get(&url)
                .call()
                .map_err(|err| err.to_string())?;
            let mut body = resp.into_reader();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut body, &mut text).map_err(|err| err.to_string())?;
            Ok(())
        }
    }
}


pub(crate) fn fetch_bytes(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, ThumbFetchError> {
    let resp = match agent.get(url).call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, resp)) => {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut resp.into_reader(), &mut text);
            let trimmed = text.trim();
            let message = if trimmed.is_empty() {
                format!("HTTP {code}")
            } else {
                format!("HTTP {code}: {trimmed}")
            };
            let expired = code == 403
                && (trimmed.contains("link_expired") || trimmed.contains("\"reason\":\"expired\""));
            return Err(if expired {
                ThumbFetchError::LinkExpired(message)
            } else {
                ThumbFetchError::Other(message)
            });
        }
        Err(err) => return Err(ThumbFetchError::Other(err.to_string())),
    };
    let mut body = resp.into_reader();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut body, &mut bytes)
        .map_err(|err| ThumbFetchError::Other(err.to_string()))?;
    Ok(bytes)
}
