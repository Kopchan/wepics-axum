use crate::*;

pub(crate) fn scroll_to_start_fab(
    s: &AppState,
    dark: bool,
    accent: rune::Color,
    horizontal: bool,
) -> Option<El> {
    let scrolled = if horizontal {
        s.scroll_x.get() > 0.5
    } else {
        s.scroll_y.get() > 0.5
    };
    if !scrolled {
        return None;
    }
    let symbol = if horizontal { "←" } else { "↑" };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let _ = accent;
    Some(
        smooth_interactive(
            row()
                .key("scroll-start-fab")
                .no_window_drag()
                .role("button")
                .label("Scroll to start")
                .focusable(true)
                .hit()
                .size(44.0, 44.0)
                .center()
                .radius(22.0)
                .backdrop_blur(18.0)
                .fill(if dark {
                    oklcha(0.16, 0.004, 265.0, 0.72)
                } else {
                    oklcha(0.98, 0.002, 265.0, 0.78)
                })
                .hover_fill(if dark {
                    oklcha(0.22, 0.004, 265.0, 0.82)
                } else {
                    oklcha(0.93, 0.002, 265.0, 0.86)
                })
                .press_fill(if dark {
                    oklcha(0.12, 0.004, 265.0, 0.86)
                } else {
                    oklcha(0.88, 0.002, 265.0, 0.90)
                })
                .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
                .hover_border(oklcha(0.5, 0.0, 0.0, 0.30))
                .shadow(8.0, 18.0, oklcha(0.0, 0.0, 0.0, 0.28))
                .pin(None, None, Some(18.0), Some(80.0))
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    s.scroll_x.set(0.0);
                    s.scroll_y.set(0.0);
                    s.titlebar_scrolled = false;
                    s.titlebar_hidden = false;
                    s.session_dirty = true;
                    tx.scroll_to("scroll", 0.0, 0.0);
                    tx.animated();
                })
                .child(text(symbol).font(TextStyle::new(19.0, 650.0)).color(fg)),
        )
        .transition(Transition::offset(0.0, 10.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.18, Easing::EASE_OUT),
            Curve::tween(0.14, Easing::EASE_OUT),
        ),
    )
}


pub(crate) fn ring_points(center: [f32; 2], radius: f32, fraction: f32, closed: bool) -> Vec<[f32; 2]> {
    let fraction = fraction.clamp(0.0, 1.0);
    let full_segments = 72usize;
    let steps = if closed {
        full_segments
    } else {
        (fraction * full_segments as f32)
            .ceil()
            .clamp(1.0, full_segments as f32) as usize
    };
    let sweep = if closed {
        std::f32::consts::TAU
    } else {
        fraction * std::f32::consts::TAU
    };
    let count = if closed { steps } else { steps + 1 };
    let mut points = Vec::with_capacity(count);
    for index in 0..count {
        let angle = -std::f32::consts::FRAC_PI_2 + sweep * (index as f32 / steps as f32);
        let (sin, cos) = angle.sin_cos();
        points.push([center[0] + radius * cos, center[1] + radius * sin]);
    }
    points
}


pub(crate) fn index_progress_fractions(job: &IndexEvent) -> (f32, f32) {
    let ratio = |done: u64, total: u64| -> f32 {
        if total == 0 {
            0.0
        } else {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        }
    };
    match job.phase.as_str() {
        "scanning" => {
            let walk = if job.walk_total > 0 {
                ratio(job.walk_done, job.walk_total)
            } else if job.dirs_total > 0 {
                ratio(job.dirs_done, job.dirs_total)
            } else {
                0.0
            };
            (walk, 0.0)
        }
        "indexing" => {
            let indexed = if job.files_total > 0 {
                ratio(job.files_done, job.files_total)
            } else if job.albums_total > 0 {
                ratio(job.albums_done, job.albums_total)
            } else {
                0.0
            };
            (1.0, indexed)
        }
        "done" => (1.0, 1.0),
        _ => (0.0, 0.0),
    }
}


pub(crate) fn progress_ring_shape(
    size: [f32; 2],
    white_fraction: f32,
    accent_fraction: f32,
    active: bool,
    track: rune::Color,
    white: rune::Color,
    accent: rune::Color,
) -> Shape {
    let diameter = size[0].min(size[1]);
    if diameter <= 0.0 || !active {
        return Shape::new();
    }
    let center = [size[0] * 0.5, size[1] * 0.5];
    let radius = (diameter * 0.5 - 2.6).max(1.0);
    let mut shape = Shape::with_capacity(4);
    let track_points = ring_points(center, radius, 1.0, true);
    shape = shape.stroke_with(track_points, true, 2.2, LineCap::Round, track);
    if active {
        if white_fraction > 0.001 {
            let closed = white_fraction >= 0.999;
            let points = ring_points(center, radius, white_fraction, closed);
            shape = shape.stroke_with(points, closed, 2.8, LineCap::Round, white);
        }
        if accent_fraction > 0.001 {
            let closed = accent_fraction >= 0.999;
            let points = ring_points(center, radius, accent_fraction, closed);
            shape = shape.stroke_with(points, closed, 2.8, LineCap::Round, accent);
        }
    }
    shape
}


pub(crate) fn index_phase_label(job: &IndexEvent) -> &'static str {
    match job.phase.as_str() {
        "scanning" => "Walk",
        "indexing" => "Indexing",
        "done" => "Done",
        "error" => "Error",
        _ => "Indexing",
    }
}


pub(crate) fn format_duration(secs: f64) -> String {
    let total = if secs.is_finite() {
        secs.max(0.0).round() as u64
    } else {
        0
    };
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}h{minutes:02}m{seconds:02}s")
    } else if minutes > 0 {
        format!("{minutes}m{seconds:02}s")
    } else {
        format!("{seconds}s")
    }
}


pub(crate) fn index_refresh_fab(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let job = s.active_index_job();
    let active = job.is_some();
    let (white_fraction, accent_fraction) = job.map(index_progress_fractions).unwrap_or((0.0, 0.0));
    let track = oklcha(0.55, 0.0, 0.0, 0.22);
    let white = oklch(1.0, 0.0, 0.0);
    let label = match job {
        Some(job) => format!(
            "{} · {} — {}",
            index_phase_label(job),
            job.album_name,
            if job.nested { "nested" } else { "album" }
        ),
        None => "Refresh album".to_string(),
    };
    let circle_fill = if dark {
        oklcha(0.16, 0.004, 265.0, 0.72)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.78)
    };
    let circle_hover = if dark {
        oklcha(0.22, 0.004, 265.0, 0.82)
    } else {
        oklcha(0.93, 0.002, 265.0, 0.86)
    };
    row()
        .key("index-refresh-fab")
        .no_window_drag()
        .role("button")
        .label(label)
        .focusable(true)
        .hit()
        .size(54.0, 54.0)
        .center()
        .radius(27.0)
        .fill(oklcha(0.5, 0.0, 0.0, 0.0))
        .hover_fill(oklcha(0.0, 0.0, 0.0, 0.0))
        .hover_group()
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.08, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .scale(1.0)
        .hover_scale(1.05)
        .press_scale(0.96)
        .shape_with(move |size, _scale| {
            progress_ring_shape(
                size,
                white_fraction,
                accent_fraction,
                active,
                track,
                white,
                accent,
            )
        })
        .pin(None, None, Some(13.0), Some(18.0))
        .on_hover_change(|s: &mut AppState, inside, tx: &mut Tx| {
            if s.index_hover != inside {
                s.index_hover = inside;
                tx.instant();
            }
        })
        .on_press(|s: &mut AppState, tx: &mut Tx| s.trigger_index_refresh(tx))
        .child(
            row()
                .key("index-refresh-circle")
                .size(42.0, 42.0)
                .center()
                .radius(21.0)
                .backdrop_blur(18.0)
                .fill(circle_fill)
                .hover_fill(circle_hover)
                .hover_group_pointer()
                .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
                .shadow(8.0, 18.0, oklcha(0.0, 0.0, 0.0, 0.28))
                .child(
                    rune::icon(&REFRESH_ICON, 18.0)
                        .color(fg)
                        .group_color(fg)
                        .a11y_hidden(),
                ),
        )
        .transition(Transition::offset(0.0, 10.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.18, Easing::EASE_OUT),
            Curve::tween(0.14, Easing::EASE_OUT),
        )
}


pub(crate) fn index_delta_cell(
    known: u64,
    added: u64,
    deleted: u64,
    fg: rune::Color,
    green: rune::Color,
    red: rune::Color,
) -> El {
    let mut row = row().items_center().gap(4.0).child(
        text(known.to_string())
            .font(TextStyle::new(11.5, 600.0))
            .color(fg),
    );
    if added > 0 {
        row = row.child(
            text(format!("+{added}"))
                .font(TextStyle::new(11.5, 650.0))
                .color(green),
        );
    }
    if deleted > 0 {
        row = row.child(
            text(format!("-{deleted}"))
                .font(TextStyle::new(11.5, 650.0))
                .color(red),
        );
    }
    row
}


pub(crate) fn index_details_panel(s: &AppState, dark: bool, accent: rune::Color) -> Option<El> {
    if !s.index_hover {
        return None;
    }
    let active_job = s.active_index_job();
    let job = active_job.or(s.index_last_done.as_ref())?;
    let active = active_job.is_some();
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.72, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let green = if dark {
        oklch(0.76, 0.16, 145.0)
    } else {
        oklch(0.52, 0.16, 145.0)
    };
    let red = if dark {
        oklch(0.70, 0.19, 25.0)
    } else {
        oklch(0.52, 0.19, 25.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let mut content = col().w_full().gap(7.0);
    let phase_label = if !active && job.phase == "done" {
        "Indexed"
    } else {
        index_phase_label(job)
    };
    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(
                    el().size(7.0, 7.0)
                        .radius(3.5)
                        .fill(if active { accent } else { muted }),
                )
                .child(
                    text(phase_label)
                        .font(TextStyle::new(12.5, 650.0))
                        .color(fg),
                ),
        )
        .child(
            text(format_duration(job.duration_secs))
                .font(TextStyle::new(11.5, 600.0))
                .color(fg),
        );
    content = content.child(header);
    let album_text = if job.album_name.trim().is_empty() {
        job.album_hash.clone()
    } else {
        job.album_name.clone()
    };
    content = content.child(
        text(album_text)
            .max_w(240.0)
            .truncate()
            .font(TextStyle::new(11.0, 500.0))
            .color(muted),
    );
    if let Some(current) = &job.current {
        content = content.child(
            text(current.clone())
                .max_w(240.0)
                .truncate()
                .font(TextStyle::new(10.5, 450.0))
                .color(muted),
        );
    }
    if job.nested {
        content = content.child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text("Albums passed")
                        .font(TextStyle::new(11.5, 500.0))
                        .color(fg),
                )
                .child(
                    text(format!("{} / {}", job.albums_done, job.albums_total))
                        .font(TextStyle::new(11.5, 600.0))
                        .color(fg),
                ),
        );
    }
    content = content.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                text("Media passed")
                    .font(TextStyle::new(11.5, 500.0))
                    .color(fg),
            )
            .child(
                text(format!("{} / {}", job.files_done, job.files_total))
                    .font(TextStyle::new(11.5, 600.0))
                    .color(fg),
            ),
    );
    let divider = el().w_full().h(1.0).fill(oklcha(0.5, 0.0, 0.0, 0.14));
    content = content.child(divider);
    content = content.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(text("Media").font(TextStyle::new(11.5, 550.0)).color(fg))
            .child(index_delta_cell(
                job.existing_media,
                job.new_media,
                job.deleted_media,
                fg,
                green,
                red,
            )),
    );
    content = content.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(text("Albums").font(TextStyle::new(11.5, 550.0)).color(fg))
            .child(index_delta_cell(
                job.existing_albums,
                job.new_albums,
                job.deleted_albums,
                fg,
                green,
                red,
            )),
    );
    if active && s.index_active.len() > 1 {
        content = content.child(
            text(format!("{} index jobs running", s.index_active.len()))
                .font(TextStyle::new(10.5, 500.0))
                .color(muted),
        );
    }
    Some(
        col()
            .key("index-details-panel")
            .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .anchored("index-refresh-fab", Side::Left, Align::End, 8.0)
            .w(272.0)
            .padding(12.0)
            .radius(14.0)
            .backdrop_blur(18.0)
            .fill(panel_bg)
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
            .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
            .child(content),
    )
}


pub(crate) fn new_media_overlay(s: &AppState, dark: bool, accent: rune::Color) -> Option<El> {
    let added = s.pending_new_count;
    let removed = s.pending_deleted_count;
    if (added <= 0 && removed <= 0) || !s.is_scrolled() {
        return None;
    }
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(if added == 1 {
            "1 new media".to_string()
        } else {
            format!("{added} new media")
        });
    }
    if removed > 0 {
        parts.push(format!("{removed} removed"));
    }
    let label = parts.join(" · ");
    let fg = if dark {
        oklch(0.97, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let red = if dark {
        oklch(0.70, 0.19, 25.0)
    } else {
        oklch(0.52, 0.19, 25.0)
    };
    let fill = if dark {
        oklcha(0.18, 0.004, 265.0, 0.78)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.86)
    };
    let hover_fill = if dark {
        oklcha(0.24, 0.004, 265.0, 0.88)
    } else {
        oklcha(0.94, 0.002, 265.0, 0.92)
    };
    let mut button = row()
        .key("new-media-button")
        .no_window_drag()
        .role("button")
        .label(format!("Show {label}"))
        .focusable(true)
        .hit()
        .h(34.0)
        .px(14.0)
        .gap(8.0)
        .items_center()
        .radius(17.0)
        .backdrop_blur(18.0)
        .fill(fill)
        .hover_fill(hover_fill)
        .press_fill(subtle_press_fill(dark))
        .border(1.0, accent)
        .hover_border(accent.brightness(1.12))
        .shadow(8.0, 20.0, oklcha(0.0, 0.0, 0.0, 0.30))
        .on_press(|s: &mut AppState, tx: &mut Tx| s.show_new_media(tx))
        .child(rune::icon(&REFRESH_ICON, 14.0).color(accent).a11y_hidden());
    if added > 0 {
        let new_label = if added == 1 {
            "1 new media".to_string()
        } else {
            format!("{added} new media")
        };
        button = button.child(text(new_label).font(TextStyle::new(12.0, 650.0)).color(fg));
    }
    if removed > 0 {
        button = button.child(
            text(format!("-{removed} removed"))
                .font(TextStyle::new(12.0, 650.0))
                .color(red),
        );
    }
    let button = smooth_interactive(button);
    Some(
        row()
            .key("new-media-overlay")
            .no_window_drag()
            .pin(Some(0.0), Some(TITLEBAR_H + 10.0), Some(0.0), None)
            .justify_center()
            .items_center()
            .child(button)
            .transition(Transition::offset(0.0, -8.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.18, Easing::EASE_OUT),
                Curve::tween(0.14, Easing::EASE_OUT),
            ),
    )
}


pub(crate) fn nested_switch_el(s: &AppState, dark: bool, accent: rune::Color, key: &str, label: &str) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.70, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let control_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.10)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let control_border = oklcha(0.5, 0.0, 0.0, 0.16);
    smooth_interactive(
        row()
            .key(key.to_string())
            .no_window_drag()
            .role("switch")
            .label("Show nested media")
            .checked(s.nested)
            .focusable(true)
            .hit()
            .h(30.0)
            .px(8.0)
            .gap(6.0)
            .items_center()
            .radius(8.0)
            .fill(control_fill)
            .hover_fill(control_hover_fill(dark))
            .press_fill(control_press_fill(dark))
            .border(1.0, control_border)
            .hover_border(control_hover_border(dark))
            .hover_group()
            .on_press(|s: &mut AppState, tx: &mut Tx| s.toggle_nested(tx))
            .child(
                text(label)
                    .font(TextStyle::new(11.5, 550.0))
                    .color(if s.nested { fg } else { muted })
                    .group_color(fg),
            )
            .child(
                row()
                    .size(28.0, 16.0)
                    .radius(8.0)
                    .fill(if s.nested {
                        accent
                    } else if dark {
                        oklcha(0.5, 0.0, 0.0, 0.30)
                    } else {
                        oklcha(0.3, 0.0, 0.0, 0.22)
                    })
                    .child(
                        el().absolute(if s.nested { 14.0 } else { 2.0 }, 2.0)
                            .size(12.0, 12.0)
                            .radius(6.0)
                            .fill(oklch(1.0, 0.0, 0.0)),
                    ),
            ),
    )
}


pub(crate) fn empty_album_link(child: &BreadcrumbChild, index: usize, dark: bool, accent: rune::Color) -> El {
    let key = child
        .alias
        .as_deref()
        .filter(|alias| !alias.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| child.hash.clone());
    let label = if child.label.trim().is_empty() {
        child.hash.clone()
    } else {
        child.label.clone()
    };
    let nav_key = key.clone();
    let tab_key = key.clone();
    let window_key = key;
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    smooth_interactive(
        row()
            .key(format!("empty-subalbum-{index}-{window_key}"))
            .no_window_drag()
            .role("button")
            .label(format!("Open {label}"))
            .focusable(true)
            .hit()
            .h(30.0)
            .px(10.0)
            .gap(5.0)
            .items_center()
            .radius(8.0)
            .fill(transparent)
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .hover_group()
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.navigate_breadcrumb(&nav_key, tx))
            .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                s.open_album_new_tab(&tab_key, tx)
            })
            .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                s.open_album_new_window(&window_key, tx)
            })
            .child(
                text(label)
                    .max_w(220.0)
                    .truncate()
                    .font(TextStyle::new(12.0, 550.0))
                    .color(accent)
                    .group_color(accent),
            )
            .child(
                rune::icon(&rune_kit::glyphs::CHEVRON_RIGHT, 9.0)
                    .color(accent)
                    .group_color(accent)
                    .a11y_hidden(),
            ),
    )
}


pub(crate) fn empty_state(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.70, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let children = s
        .breadcrumbs
        .last()
        .map(|crumb| crumb.children.as_slice())
        .unwrap_or(&[]);
    let nested_offers_media = !s.nested && (album_has_subalbums(s) || s.album_nested_media > 0);
    let indexing = s.album_info_loaded && !s.album_indexed;
    let mut content = col()
        .key("empty-content")
        .items_center()
        .gap(10.0)
        .max_w(560.0);
    if let Some(err) = &s.media_error {
        content = content
            .child(
                text("Could not load media")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text(err.clone())
                    .max_w(520.0)
                    .font(TextStyle::new(12.0, 450.0))
                    .color(muted),
            );
    } else if !s.media_loaded {
        content = content.child(
            text(if s.started {
                "Loading media…"
            } else {
                "Connecting…"
            })
            .font(TextStyle::new(14.0, 450.0))
            .color(muted),
        );
    } else if indexing {
        content = content
            .child(
                text("Indexing media…")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text("The album is being indexed. Media will appear automatically.")
                    .font(TextStyle::new(12.0, 450.0))
                    .color(muted),
            );
    } else if s.filters.active_count() > 0 || s.show_hidden {
        content = content
            .child(
                text("No media matches filters")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text("Adjust the filters in the Filter panel to show more media.")
                    .font(TextStyle::new(12.0, 450.0))
                    .color(muted),
            );
    } else if nested_offers_media {
        content = content
            .child(
                text("No direct media")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text("Turn on Nested to include media from subalbums.")
                    .font(TextStyle::new(12.0, 450.0))
                    .color(muted),
            )
            .child(row().pt(2.0).child(nested_switch_el(
                s,
                dark,
                accent,
                "empty-nested-toggle",
                "Show nested media",
            )));
    } else {
        content = content
            .child(
                text("No media in this album")
                    .font(TextStyle::new(15.0, 650.0))
                    .color(fg),
            )
            .child(
                text(if s.album_info_loaded && s.album_indexed {
                    "The album is indexed and contains no media."
                } else {
                    "Nothing to show here yet."
                })
                .font(TextStyle::new(12.0, 450.0))
                .color(muted),
            );
    }
    if s.media_loaded && s.media_error.is_none() && !indexing && !children.is_empty() {
        let mut links = row().flex_wrap().justify_center().gap(6.0);
        for (index, child) in children.iter().enumerate() {
            links = links.child(empty_album_link(child, index, dark, accent));
        }
        content = content.child(
            col()
                .items_center()
                .gap(4.0)
                .pt(6.0)
                .child(
                    text("Subalbums")
                        .font(TextStyle::new(11.0, 650.0))
                        .color(muted),
                )
                .child(links)
                .child(
                    text(
                        "Click to open · middle-click for a new tab · Shift+click for a new window",
                    )
                    .font(TextStyle::new(11.0, 450.0))
                    .color(muted),
                ),
        );
    }
    col()
        .key("empty")
        .w_full()
        .grow(1.0)
        .pt(TITLEBAR_H)
        .center()
        .child(content)
}


pub(crate) fn debug_hud(s: &AppState, dark: bool) -> El {
    let fg = if dark {
        oklch(0.95, 0.003, 265.0)
    } else {
        oklch(0.18, 0.005, 265.0)
    };
    let capsule_bg = if dark {
        oklcha(0.10, 0.004, 265.0, 0.55)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.62)
    };
    let capsule_border = oklcha(0.5, 0.0, 0.0, 0.14);
    let fps = s.fps.lock().ok().and_then(|meter| meter.active_fps());
    let fps_text = match fps {
        Some(fps) => format!("{fps:.0} fps · {:.1} ms", 1000.0 / fps),
        None => "idle".to_string(),
    };
    let items_text = if s.total > 0 {
        format!("{} / {} items", s.items.len(), s.total)
    } else {
        format!("{} items", s.items.len())
    };
    let status_text = if s.media_error.is_some() && !s.status.trim().is_empty() {
        format!("{} · {}", items_text, s.status.trim())
    } else if s.page_in_flight {
        format!("{} · loading page {}", items_text, s.next_page.max(1))
    } else if s.next_page > 1 {
        format!("{} · page {}", items_text, s.next_page - 1)
    } else {
        items_text
    };
    let status_capsule = row()
        .key("debug-status-capsule")
        .h(28.0)
        .px(12.0)
        .center()
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(capsule_bg)
        .border(1.0, capsule_border)
        .child(
            text(status_text)
                .max_w(520.0)
                .truncate()
                .font(TextStyle::new(11.0, 500.0))
                .color(fg),
        );
    let fps_capsule = row()
        .key("debug-fps-capsule")
        .h(28.0)
        .px(12.0)
        .center()
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(capsule_bg)
        .border(1.0, capsule_border)
        .child(text(fps_text).font(TextStyle::new(11.0, 600.0)).color(fg));
    row()
        .key("debug-hud")
        .pin(Some(0.0), None, Some(0.0), Some(14.0))
        .h(28.0)
        .justify_center()
        .items_center()
        .gap(8.0)
        .no_window_drag()
        .child(status_capsule)
        .child(fps_capsule)
}
