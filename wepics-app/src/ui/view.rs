use crate::*;

pub(crate) fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let win = cx.window_size();
    let insets = cx.chrome_insets();
    if insets.leading > s.titlebar_leading_inset.get() {
        s.titlebar_leading_inset.set(insets.leading);
    }
    if insets.trailing > s.titlebar_trailing_inset.get() {
        s.titlebar_trailing_inset.set(insets.trailing);
    }
    let leading_inset = s.titlebar_leading_inset.get();
    #[cfg(target_os = "windows")]
    let default_trailing_inset = Titlebar::CAPTION_BUTTON_WIDTH * 3.0;
    #[cfg(not(target_os = "windows"))]
    let default_trailing_inset = 0.0;
    let trailing_inset = s.titlebar_trailing_inset.get().max(default_trailing_inset);
    s.viewport_w.set(win.0);
    s.viewport_h.set(win.1 - TITLEBAR_H);
    s.scale.set(cx.env().scale.max(1.0));
    let dark = cx.system_dark();
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    cx.caption_color(fg);
    let hide_titlebar = s.titlebar_hidden;
    cx.set_titlebar(Titlebar::new(TITLEBAR_H).controls(!hide_titlebar));
    let accent = cx.accent();
    let horizontal = s.is_horizontal();
    let has_breadcrumbs = !s.breadcrumbs.is_empty();
    let breadcrumbs_in_titlebar =
        show_titlebar_breadcrumbs(s, win.0, leading_inset, trailing_inset);
    let in_content_breadcrumbs = has_breadcrumbs && !breadcrumbs_in_titlebar;
    let top_pad = if horizontal {
        TITLEBAR_H
    } else if in_content_breadcrumbs {
        0.0
    } else {
        TITLEBAR_H
    };
    let bg = if dark {
        oklch(0.145, 0.005, 265.0)
    } else {
        oklch(0.985, 0.002, 265.0)
    };
    let body = if s.items.is_empty() {
        empty_state(s, dark, accent)
    } else {
        let version = s.layout.version;
        match s.mode {
            LayoutMode::Justified => {
                if s.orientation == Orientation::Horizontal {
                    row()
                        .key("justified-h")
                        .h_full()
                        .pt(top_pad)
                        .pb(PAD_X)
                        .pl(PAD_X)
                        .pr(PAD_X)
                        .virtual_cols(
                            s.layout.rows.len(),
                            s.target_size + GAP,
                            |_: &AppState, i| format!("jc-{i}").into(),
                            move |s: &AppState, i| build_justified_col(s, i),
                        )
                        .virtual_row_heights(|s: &AppState, i| {
                            s.layout
                                .rows
                                .get(i)
                                .map_or(s.target_size + GAP, |r| r.total_h)
                        })
                        .virtual_row_heights_version(version)
                        .virtual_rows_version(version)
                        .virtual_overscan(2.0, 0.5)
                        .virtual_fill(VirtualFill::Lazy)
                } else {
                    col()
                        .key("justified")
                        .w_full()
                        .px(PAD_X)
                        .pt(top_pad)
                        .pb(PAD_X)
                        .growth(GrowthSpec::default())
                        .virtual_rows_key_with(
                            s.layout.rows.len(),
                            s.target_size + GAP,
                            |_: &AppState, i, emit| emit(&format!("row-{i}")),
                            move |s: &AppState, i| build_justified_row(s, i),
                        )
                        .virtual_row_heights(|s: &AppState, i| {
                            s.layout
                                .rows
                                .get(i)
                                .map_or(s.target_size + GAP, |r| r.total_h)
                        })
                        .virtual_row_heights_version(version)
                        .virtual_rows_version(version)
                        .virtual_overscan(2.0, 0.5)
                        .virtual_fill(VirtualFill::Lazy)
                }
            }
            LayoutMode::Masonry => {
                if s.orientation == Orientation::Horizontal {
                    row()
                        .key("masonry-h")
                        .h_full()
                        .pt(top_pad)
                        .pb(PAD_X)
                        .pl(PAD_X)
                        .pr(PAD_X)
                        .virtual_cols(
                            s.layout.strips.len(),
                            MASONRY_BAND_W,
                            |_: &AppState, i| format!("hb-{i}").into(),
                            move |s: &AppState, i| build_horizontal_band(s, i),
                        )
                        .virtual_row_heights(|s: &AppState, i| {
                            s.layout.strips.get(i).map_or(MASONRY_BAND_W, |st| st.h)
                        })
                        .virtual_row_heights_version(version)
                        .virtual_rows_version(version)
                        .virtual_overscan(2.0, 0.5)
                        .virtual_fill(VirtualFill::Lazy)
                } else {
                    col()
                        .key("masonry")
                        .w_full()
                        .px(PAD_X)
                        .pt(top_pad)
                        .pb(PAD_X)
                        .growth(GrowthSpec::default())
                        .virtual_rows_key_with(
                            s.layout.strips.len(),
                            MASONRY_STRIP_H,
                            |_: &AppState, i, emit| emit(&format!("m-{i}")),
                            move |s: &AppState, i| build_masonry_strip(s, i),
                        )
                        .virtual_row_heights(|s: &AppState, i| {
                            s.layout.strips.get(i).map_or(MASONRY_STRIP_H, |st| st.h)
                        })
                        .virtual_row_heights_version(version)
                        .virtual_rows_version(version)
                        .virtual_overscan(2.0, 0.5)
                        .virtual_fill(VirtualFill::Lazy)
                }
            }
        }
    };
    let active_backdrop = cx.window_backdrop();
    let root_bg = if active_backdrop.is_active() {
        oklcha(0.0, 0.0, 0.0, 0.0)
    } else if dark {
        oklch(0.0, 0.0, 0.0)
    } else {
        oklch(1.0, 0.0, 0.0)
    };
    let _ = bg;
    let scroll_content = if !horizontal && in_content_breadcrumbs {
        col()
            .key("scroll-content")
            .w_full()
            .child(
                row()
                    .w_full()
                    .pt(TITLEBAR_H + 2.0)
                    .pl(PAD_X - 4.0)
                    .child(breadcrumb_bar(s, dark, false)),
            )
            .child(body)
    } else {
        body
    };
    let scroll = if horizontal {
        row()
            .key("scroll")
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .scroll_x()
            .scroll_x_wheel(true)
            .on_scroll_offset_state(|s: &mut AppState, pos, tx| {
                let old_x = s.scroll_x.get();
                let old_y = s.scroll_y.get();
                s.scroll_x.set(pos.offset[0]);
                s.scroll_y.set(pos.offset[1]);
                if (old_x - pos.offset[0]).abs() > 0.01 || (old_y - pos.offset[1]).abs() > 0.01 {
                    s.session_dirty = true;
                    s.breadcrumb_scrolled_hidden = true;
                    s.breadcrumb_reveal_until = None;
                    s.breadcrumb_bar_hover = false;
                    s.breadcrumb_menu = None;
                }
                let delta_x = pos.offset[0] - old_x;
                if delta_x > 0.01 {
                    if !s.titlebar_hidden {
                        s.titlebar_hidden = true;
                        s.settings_open = false;
                        s.sort_open = false;
                        s.filter_open = false;
                        s.filter_resolution_open = false;
                        s.filter_ratio_open = false;
                        s.breadcrumb_menu = None;
                        tx.animated();
                    }
                } else if delta_x < -0.01 && s.titlebar_hidden {
                    s.titlebar_hidden = false;
                    tx.animated();
                }
                if s.titlebar_scrolled {
                    s.titlebar_scrolled = false;
                }
            })
            .child(scroll_content)
    } else {
        col()
            .key("scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_scroll_offset_state(|s: &mut AppState, pos, tx| {
                let old_x = s.scroll_x.get();
                let old_y = s.scroll_y.get();
                s.scroll_x.set(pos.offset[0]);
                s.scroll_y.set(pos.offset[1]);
                if (old_x - pos.offset[0]).abs() > 0.01 || (old_y - pos.offset[1]).abs() > 0.01 {
                    s.session_dirty = true;
                }
                let delta_y = pos.offset[1] - old_y;
                if delta_y > 0.01 {
                    if !s.titlebar_hidden {
                        s.titlebar_hidden = true;
                        s.settings_open = false;
                        s.sort_open = false;
                        s.filter_open = false;
                        s.filter_resolution_open = false;
                        s.filter_ratio_open = false;
                        s.breadcrumb_menu = None;
                        tx.animated();
                    }
                } else if delta_y < -0.01 && s.titlebar_hidden {
                    s.titlebar_hidden = false;
                    tx.animated();
                }
                let scrolled = pos.offset[1] > 0.5;
                if s.titlebar_scrolled != scrolled {
                    s.titlebar_scrolled = scrolled;
                    tx.animated();
                }
            })
            .child(scroll_content)
    };
    let scroll = scroll
        .accepts_payload(|s: &AppState, payload| {
            payload
                .downcast_ref::<TabDragPayload>()
                .is_some_and(|payload| payload.source_window == s.window_key)
        })
        .on_payload_drop(|s: &mut AppState, payload, point, tx: &mut Tx| {
            let Some(payload) = payload.downcast_ref::<TabDragPayload>() else {
                return;
            };
            if payload.source_window != s.window_key {
                return;
            }
            let screen = s.screen_point_for_window(point.window_x, point.window_y);
            s.tab_drop_hover = None;
            s.detach_tab_to_new_window(payload.source_tab_id, screen, tx);
        });
    let mut root = col().w_full().h_full().fill(root_bg).child(scroll);
    if horizontal && in_content_breadcrumbs {
        root = root.child(
            el().key("breadcrumb-zone")
                .pin(Some(0.0), Some(TITLEBAR_H), Some(0.0), None)
                .h(72.0)
                .on_hover_change(|s: &mut AppState, inside, tx: &mut Tx| {
                    if inside {
                        s.breadcrumb_zone_hover = true;
                        s.reveal_horizontal_breadcrumbs();
                    } else {
                        s.breadcrumb_zone_hover = false;
                        if !s.breadcrumb_bar_hover && s.breadcrumb_menu.is_none() {
                            s.breadcrumb_reveal_until = None;
                        }
                    }
                    tx.instant();
                }),
        );
        let visible = s.horizontal_breadcrumbs_visible();
        root = root.child(
            breadcrumb_bar(s, dark, true)
                .opacity(if visible { 1.0 } else { 0.0 })
                .opacity_motion(Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT))
                .on_hover_change(|s: &mut AppState, inside, tx: &mut Tx| {
                    if inside {
                        s.breadcrumb_bar_hover = true;
                        s.reveal_horizontal_breadcrumbs();
                    } else {
                        s.breadcrumb_bar_hover = false;
                        if !s.breadcrumb_zone_hover && s.breadcrumb_menu.is_none() {
                            s.breadcrumb_reveal_until = None;
                        }
                    }
                    tx.instant();
                })
                .pin(Some(PAD_X), Some(TITLEBAR_H + 6.0), None, None),
        );
    }
    root = root.child(titlebar(
        s,
        dark,
        leading_inset,
        trailing_inset,
        accent,
        active_backdrop.is_active(),
        !horizontal && s.titlebar_scrolled && !s.titlebar_hidden,
        breadcrumbs_in_titlebar,
    ));
    if !hide_titlebar && let Some(fab) = scroll_to_start_fab(s, dark, accent, horizontal) {
        root = root.child(fab);
    }
    if !hide_titlebar {
        root = root.child(index_refresh_fab(s, dark, accent));
        if let Some(panel) = index_details_panel(s, dark, accent) {
            root = root.child(panel);
        }
    }
    if let Some(overlay) = new_media_overlay(s, dark, accent) {
        root = root.child(overlay);
    }
    if s.show_debug {
        root = root.child(debug_hud(s, dark));
    }
    if s.settings_open {
        root = root.child(settings_panel(s, dark, accent));
    }
    if s.sort_open {
        root = root.child(sort_panel(s, dark, accent));
    }
    if s.filter_open {
        root = root.child(filter_panel(s, dark, accent));
    }
    if let Some(menu) = breadcrumb_menu(s, dark) {
        root = root.child(menu);
    }
    if let Some(menu) = media_context_menu(s, dark, accent) {
        root = root.child(menu);
    }
    let root = root.on_button(|s: &mut AppState, button: PointerButton, tx: &mut Tx| match button {
        PointerButton::Back => {
            s.navigate_history_back(tx);
            true
        }
        PointerButton::Forward => {
            s.navigate_history_forward(tx);
            true
        }
        _ => false,
    });
    root.hover_motion_within(
        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
    )
}
