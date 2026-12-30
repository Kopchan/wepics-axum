use crate::*;

pub(crate) fn approx_text_width(text: &str, size: f32) -> f32 {
    let units: f32 = text
        .chars()
        .map(|ch| match ch {
            ' ' => 0.30,
            'i' | 'l' | 'I' | '.' | ',' | ':' | ';' | '!' | '\'' => 0.30,
            'm' | 'w' | 'M' | 'W' => 0.86,
            _ => 0.56,
        })
        .sum();
    units * size
}


pub(crate) fn titlebar_center_width(s: &AppState) -> f32 {
    if s.tabs.len() <= 1 {
        let title = if s.album_display.trim().is_empty() {
            s.album.trim()
        } else {
            s.album_display.trim()
        };
        approx_text_width(title, 14.0).min(320.0)
    } else {
        let count = s.tabs.len() as f32;
        count * TAB_WIDTH + count * 4.0 + TITLEBAR_ICON_BUTTON
    }
}


pub(crate) fn titlebar_show_home(s: &AppState, show_breadcrumbs: bool) -> bool {
    !show_breadcrumbs && s.album != "root"
}


pub(crate) fn titlebar_nav_width(s: &AppState, show_home: bool) -> f32 {
    let mut count = 1usize; // Back
    if s.can_go_forward() {
        count += 1;
    }
    count += 1; // Reload
    if show_home {
        count += 1;
        if s.parent_album_key().is_some() {
            count += 1;
        }
    }
    if s.tabs.len() <= 1 {
        count += 1; // New tab
    }
    let count = count as f32;
    count * TITLEBAR_ICON_BUTTON + (count - 1.0).max(0.0) * TITLEBAR_ICON_GAP
}


pub(crate) fn titlebar_controls_width(s: &AppState) -> f32 {
    let mut width = 0.0_f32;
    let mut count = 0usize;
    if album_has_subalbums(s) {
        width += approx_text_width("Nested", 11.5) + 8.0 * 2.0 + 6.0 + 28.0;
        count += 1;
    }
    let sort_label = SORT_OPTIONS[s.sort_idx].label;
    width += approx_text_width(&format!("Sort: {sort_label} ▾"), 12.0) + 11.0 * 2.0 + 4.0;
    count += 1;
    let filter_count = s.filters.active_count() + usize::from(s.show_hidden);
    width += approx_text_width("Filter", 12.0) + 11.0 * 2.0 + 4.0;
    if filter_count > 0 {
        width += 5.0 + 18.0;
    }
    count += 1;
    width += approx_text_width("View", 12.0) + 11.0 * 2.0 + 4.0;
    count += 1;
    width + 8.0 * count.saturating_sub(1) as f32
}


pub(crate) fn titlebar_left_aligned_width(
    center_width: f32,
    controls_width: f32,
    width: f32,
    leading: f32,
    trailing: f32,
) -> Option<f32> {
    if width <= 0.0 {
        return None;
    }
    let left_start = leading + 10.0;
    let right_limit = width - trailing - 10.0 - controls_width - 8.0;
    let center_left = width * 0.5 - center_width * 0.5;
    let center_right = center_left + center_width;
    if center_left >= left_start && center_right <= right_limit {
        None
    } else {
        Some((right_limit - left_start).max(0.0))
    }
}


pub(crate) fn titlebar_tabs_left_aligned_width(
    s: &AppState,
    width: f32,
    leading: f32,
    trailing: f32,
    show_home: bool,
) -> Option<f32> {
    titlebar_left_aligned_width(
        titlebar_center_width(s),
        titlebar_controls_width(s),
        width,
        leading + titlebar_nav_width(s, show_home) + 6.0,
        trailing,
    )
}


pub(crate) fn show_titlebar_breadcrumbs(s: &AppState, width: f32, leading: f32, trailing: f32) -> bool {
    if s.breadcrumbs.is_empty() || width <= 0.0 {
        return false;
    }
    if titlebar_tabs_left_aligned_width(s, width, leading, trailing, false).is_some() {
        return false;
    }
    let center_width = titlebar_center_width(s);
    let left_start = leading + 10.0 + titlebar_nav_width(s, false) + 6.0;
    let center_left = width * 0.5 - center_width * 0.5;
    let available = center_left - left_start - 12.0;
    if available <= 0.0 {
        return false;
    }
    let mut needed = 0.0;
    for (index, crumb) in s.breadcrumbs.iter().enumerate() {
        let label = if crumb.label.trim().is_empty() {
            &crumb.hash
        } else {
            &crumb.label
        };
        needed += approx_text_width(label, 11.0) + 8.0;
        if crumb.has_children {
            needed += 18.0;
        }
        if index + 1 < s.breadcrumbs.len() {
            needed += 2.0;
        }
    }
    // Keep breathing room before the centered title/tabs; the adaptive
    // condition falls back to in-content/floating breadcrumbs when tight.
    available >= needed + 8.0
}


pub(crate) fn album_has_subalbums(s: &AppState) -> bool {
    s.breadcrumbs
        .last()
        .is_some_and(|crumb| crumb.has_children || !crumb.children.is_empty())
}


pub(crate) fn titlebar_icon_button(
    key: &'static str,
    label: &'static str,
    icon: &'static Icon,
    enabled: bool,
    dark: bool,
    fg: rune::Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    smooth_interactive(
        row()
            .key(key)
            .no_window_drag()
            .role("button")
            .label(label)
            .focusable(enabled)
            .disabled(!enabled)
            .hit()
            .size(TITLEBAR_ICON_BUTTON, TITLEBAR_ICON_BUTTON)
            .center()
            .radius(7.0)
            .fill(transparent)
            .hover_fill(if enabled {
                subtle_hover_fill(dark)
            } else {
                transparent
            })
            .press_fill(if enabled {
                subtle_press_fill(dark)
            } else {
                transparent
            })
            .opacity(if enabled { 1.0 } else { 0.38 })
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if enabled {
                    on_press(s, tx);
                }
            })
            .child(rune::icon(icon, 15.0).color(fg).a11y_hidden()),
    )
}


pub(crate) fn titlebar_new_tab_button(dark: bool, fg: rune::Color) -> El {
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    smooth_interactive(
        row()
            .key("new-tab-button")
            .no_window_drag()
            .role("button")
            .label("New tab")
            .focusable(true)
            .hit()
            .size(TITLEBAR_ICON_BUTTON, TITLEBAR_ICON_BUTTON)
            .center()
            .radius(7.0)
            .fill(transparent)
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .on_press(|s: &mut AppState, tx: &mut Tx| s.new_root_tab(tx))
            .on_secondary_press(|s: &mut AppState, _press, tx: &mut Tx| s.new_default_tab(tx))
            .on_middle_press(|s: &mut AppState, tx: &mut Tx| s.duplicate_current_tab(tx))
            .child(
                rune::icon(&rune_kit::glyphs::PLUS, 15.0)
                    .color(fg)
                    .a11y_hidden(),
            ),
    )
}


pub(crate) fn titlebar(
    s: &AppState,
    dark: bool,
    leading: f32,
    trailing: f32,
    accent: rune::Color,
    _backdrop_active: bool,
    elevated: bool,
    show_breadcrumbs: bool,
) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let control_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.10)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let control_border = oklcha(0.5, 0.0, 0.0, 0.16);
    let active_fill = accent;

    let nested_switch = album_has_subalbums(s)
        .then(|| nested_switch_el(s, dark, accent, "nested-toggle", "Nested"));

    let sort_label = SORT_OPTIONS[s.sort_idx].label;
    let sort_btn = smooth_interactive(
        row()
            .key("sort-button")
            .no_window_drag()
            .role("button")
            .label("Sort media")
            .focusable(true)
            .hit()
            .h(30.0)
            .px(11.0)
            .center()
            .radius(8.0)
            .fill(if s.sort_open {
                active_fill
            } else {
                control_fill
            })
            .hover_fill(if s.sort_open {
                active_fill.brightness(1.08)
            } else {
                control_hover_fill(dark)
            })
            .press_fill(if s.sort_open {
                active_fill.brightness(0.92)
            } else {
                control_press_fill(dark)
            })
            .border(1.0, control_border)
            .hover_border(control_hover_border(dark))
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                if s.settings_open {
                    s.commit_card_size_input(tx);
                }
                s.sort_open = !s.sort_open;
                s.settings_open = false;
                s.filter_open = false;
                s.filter_resolution_open = false;
                s.filter_ratio_open = false;
                s.breadcrumb_menu = None;
                tx.animated();
            })
            .child(
                text(format!("Sort: {sort_label} ▾"))
                    .font(TextStyle::new(12.0, 550.0))
                    .color(if s.sort_open {
                        oklch(0.98, 0.0, 0.0)
                    } else {
                        fg
                    }),
            ),
    );
    let filter_count = s.filters.active_count() + usize::from(s.show_hidden);
    let filter_badge = (filter_count > 0).then(|| {
        let label = if filter_count > 99 {
            "99+".to_string()
        } else {
            filter_count.to_string()
        };
        row()
            .key("filter-count-badge")
            .h(18.0)
            .min_w(18.0)
            .px(4.0)
            .center()
            .radius(9.0)
            .fill(active_fill)
            .border(
                1.0,
                if s.filter_open {
                    oklcha(0.98, 0.0, 0.0, 0.70)
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                },
            )
            .child(
                text(label)
                    .font(TextStyle::new(10.0, 700.0))
                    .color(oklch(0.98, 0.0, 0.0)),
            )
    });
    let mut filter_btn_row = row()
        .key("filter-button")
        .no_window_drag()
        .role("button")
        .label("Filter media")
        .focusable(true)
        .hit()
        .h(30.0)
        .px(11.0)
        .gap(5.0)
        .center()
        .radius(8.0)
        .fill(if s.filter_open {
            active_fill
        } else {
            control_fill
        })
        .hover_fill(if s.filter_open {
            active_fill.brightness(1.08)
        } else {
            control_hover_fill(dark)
        })
        .press_fill(if s.filter_open {
            active_fill.brightness(0.92)
        } else {
            control_press_fill(dark)
        })
        .border(1.0, if filter_count > 0 && !s.filter_open {
            accent
        } else {
            control_border
        })
        .hover_border(control_hover_border(dark))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            if s.settings_open {
                s.commit_card_size_input(tx);
            }
            s.filter_open = !s.filter_open;
            if !s.filter_open {
                s.filter_resolution_open = false;
                s.filter_ratio_open = false;
                s.filter_hover_number = None;
                s.filter_album_error = None;
            }
            s.settings_open = false;
            s.sort_open = false;
            s.breadcrumb_menu = None;
            tx.animated();
        })
        .child(
            text("Filter")
                .font(TextStyle::new(12.0, 550.0))
                .color(if s.filter_open {
                    oklch(0.98, 0.0, 0.0)
                } else {
                    fg
                }),
        );
    if let Some(badge) = filter_badge {
        filter_btn_row = filter_btn_row.child(badge);
    }
    let filter_btn = smooth_interactive(filter_btn_row);
    let view_btn = smooth_interactive(
        row()
            .key("view-button")
            .no_window_drag()
            .role("button")
            .label("View settings")
            .focusable(true)
            .hit()
            .h(30.0)
            .px(11.0)
            .center()
            .radius(8.0)
            .fill(if s.settings_open {
                active_fill
            } else {
                control_fill
            })
            .hover_fill(if s.settings_open {
                active_fill.brightness(1.08)
            } else {
                control_hover_fill(dark)
            })
            .press_fill(if s.settings_open {
                active_fill.brightness(0.92)
            } else {
                control_press_fill(dark)
            })
            .border(1.0, control_border)
            .hover_border(control_hover_border(dark))
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                if s.settings_open {
                    s.commit_card_size_input(tx);
                }
                s.settings_open = !s.settings_open;
                if s.settings_open {
                    s.sync_card_size_edit();
                } else {
                    s.card_size_hover = false;
                }
                s.sort_open = false;
                s.filter_open = false;
                s.filter_resolution_open = false;
                s.filter_ratio_open = false;
                s.breadcrumb_menu = None;
                tx.animated();
            })
            .child(
                text("View")
                    .font(TextStyle::new(12.0, 550.0))
                    .color(if s.settings_open {
                        oklch(0.98, 0.0, 0.0)
                    } else {
                        fg
                    }),
            ),
    );

    let titlebar_width = s.viewport_w.get();
    let show_home = titlebar_show_home(s, show_breadcrumbs);
    let nav_width = titlebar_nav_width(s, show_home);
    let left_aligned_width =
        titlebar_tabs_left_aligned_width(s, titlebar_width, leading, trailing, show_home);
    let left_aligned = left_aligned_width.is_some();
    let available_center_width = left_aligned_width.unwrap_or(titlebar_width);
    let single_title_max_w = if left_aligned {
        available_center_width.max(24.0)
    } else {
        320.0
    };

    let mut center = row()
        .key("titlebar-center")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .h(TITLEBAR_H)
        .items_center();
    if left_aligned {
        center = center
            .justify_start()
            .pl(leading + 10.0 + nav_width + 6.0);
    } else {
        center = center.justify_center();
    }

    if s.tabs.len() <= 1 {
        let title = if s.album_display.trim().is_empty() {
            s.album.clone()
        } else {
            s.album_display.clone()
        };
        let single_tab_id = s.tabs.first().map(|tab| tab.id);
        if s.window_count() >= 2
            && let Some(tab_id) = single_tab_id
        {
            let preview_label = title.clone();
            let drag_title = smooth_interactive(
                row()
                    .key("single-tab-title")
                    .no_window_drag()
                    .role("tab")
                    .label(title.clone())
                    .hit()
                    .h(30.0)
                    .px(6.0)
                    .items_center()
                    .radius(6.0)
                    .fill(oklcha(0.5, 0.0, 0.0, 0.0))
                    .hover_fill(subtle_hover_fill(dark))
                    .press_fill(subtle_press_fill(dark))
                    .on_drag_payload(move |s: &AppState| {
                        let tab = s.tab_session_by_id(tab_id)?;
                        Some(rune::DragPayload::new(TabDragPayload {
                            source_window: s.window_key.clone(),
                            source_tab_id: tab_id,
                            tab,
                        }))
                    })
                    .on_payload_drag_start(|s: &mut AppState, payload, tx: &mut Tx| {
                        if let Some(payload) = payload.downcast_ref::<TabDragPayload>() {
                            s.dragging_tab = Some(payload.clone());
                        }
                        s.tab_drop_hover = None;
                        tx.instant();
                    })
                    .on_payload_drag_end(|s: &mut AppState, outcome, tx: &mut Tx| {
                        s.handle_tab_drag_end(outcome, tx)
                    })
                    .drag_preview_label(preview_label)
                    .child(
                        text(title)
                            .max_w(single_title_max_w)
                            .truncate()
                            .font(TextStyle::new(14.0, 700.0))
                            .color(fg),
                    ),
            );
            center = center.child(drag_title);
        } else {
            center = center.child(
                text(title)
                    .max_w(single_title_max_w)
                    .truncate()
                    .font(TextStyle::new(14.0, 700.0))
                    .color(fg),
            );
        }
    } else {
        let tab_count = s.tabs.len() as f32;
        let tab_width = if left_aligned {
            let gaps = 4.0 * tab_count;
            ((available_center_width - gaps - TITLEBAR_ICON_BUTTON) / tab_count.max(1.0))
                .clamp(64.0, TAB_WIDTH)
        } else {
            TAB_WIDTH
        };
        let mut group = row().key("tab-group").h(TITLEBAR_H).items_center().gap(4.0);
        if left_aligned {
            group = group.max_w(available_center_width.max(1.0)).clip_x();
        }
        for (index, tab) in s.tabs.iter().enumerate() {
            let active = index == s.active_tab;
            let tab_id = tab.id;
            let tab_label = if tab.album_display.trim().is_empty() {
                tab.album.clone()
            } else {
                tab.album_display.clone()
            };
            let drop_target =
                s.tab_drop_hover == Some(index) || s.tab_drop_hover == Some(index + 1);
            let text_color = if active { oklch(0.98, 0.0, 0.0) } else { fg };
            let close_btn = smooth_interactive(
                row()
                    .key(format!("tab-close-{tab_id}"))
                    .no_window_drag()
                    .role("button")
                    .label("Close tab")
                    .focusable(true)
                    .hit()
                    .size(18.0, 18.0)
                    .center()
                    .radius(5.0)
                    .fill(oklcha(0.5, 0.0, 0.0, 0.0))
                    .hover_fill(if active {
                        oklcha(0.0, 0.0, 0.0, 0.18)
                    } else {
                        control_hover_fill(dark)
                    })
                    .press_fill(if active {
                        oklcha(0.0, 0.0, 0.0, 0.28)
                    } else {
                        control_press_fill(dark)
                    })
                    .group_opacity(0.0, 1.0)
                    .group_motion(
                        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
                        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
                    )
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.close_tab_by_id(tab_id, tx))
                    .child(
                        rune::icon(&rune_kit::glyphs::CLOSE, 10.0)
                            .color(text_color)
                            .a11y_hidden(),
                    ),
            );
            let tab_el = smooth_interactive(
                row()
                    .key(format!("tab-{tab_id}"))
                    .no_window_drag()
                    .role("tab")
                    .label(tab_label.clone())
                    .focusable(true)
                    .hit()
                    .w(tab_width)
                    .h(30.0)
                    .px(6.0)
                    .gap(4.0)
                    .items_center()
                    .radius(8.0)
                    .fill(if active { active_fill } else { control_fill })
                    .hover_fill(if active {
                        active_fill.brightness(1.08)
                    } else {
                        control_hover_fill(dark)
                    })
                    .press_fill(if active {
                        active_fill.brightness(0.92)
                    } else {
                        control_press_fill(dark)
                    })
                    .border(1.0, if drop_target { accent } else { control_border })
                    .hover_border(if drop_target {
                        accent
                    } else {
                        control_hover_border(dark)
                    })
                    .hover_group_pointer()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_tab_by_id(tab_id, tx))
                    .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.close_tab_by_id(tab_id, tx)
                    })
                    .on_drag_payload(move |s: &AppState| {
                        if s.tabs.len() < 2 {
                            return None;
                        }
                        let tab = s.tab_session_by_id(tab_id)?;
                        Some(rune::DragPayload::new(TabDragPayload {
                            source_window: s.window_key.clone(),
                            source_tab_id: tab_id,
                            tab,
                        }))
                    })
                    .on_payload_drag_start(|s: &mut AppState, payload, tx: &mut Tx| {
                        if let Some(payload) = payload.downcast_ref::<TabDragPayload>() {
                            s.dragging_tab = Some(payload.clone());
                        }
                        s.tab_drop_hover = None;
                        tx.instant();
                    })
                    .on_payload_drag_end(|s: &mut AppState, outcome, tx: &mut Tx| {
                        s.handle_tab_drag_end(outcome, tx)
                    })
                    .drag_preview_label(tab_label.clone())
                    .accepts_payload(|_s: &AppState, payload| payload.is::<TabDragPayload>())
                    .on_payload_hover(move |s: &mut AppState, hover, tx: &mut Tx| {
                        if hover.over() {
                            let insert = hover
                                .point()
                                .map(|point| {
                                    if point.x > point.w * 0.5 {
                                        index + 1
                                    } else {
                                        index
                                    }
                                })
                                .unwrap_or(index);
                            if s.tab_drop_hover != Some(insert) {
                                s.tab_drop_hover = Some(insert);
                                tx.instant();
                            }
                        } else if hover.left() && s.tab_drop_hover.is_some() {
                            s.tab_drop_hover = None;
                            tx.instant();
                        }
                    })
                    .on_payload_drop(move |s: &mut AppState, payload, point, tx: &mut Tx| {
                        let Some(payload) = payload.downcast_ref::<TabDragPayload>() else {
                            return;
                        };
                        let insert = if point.x > point.w * 0.5 {
                            index + 1
                        } else {
                            index
                        };
                        s.tab_drop_hover = None;
                        s.accept_tab_drop(payload, Some(insert), tx);
                    })
                    .child(el().w(18.0))
                    .child(
                        text(tab_label)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate()
                            .align(Align::Center)
                            .font(TextStyle::new(12.0, 550.0))
                            .color(text_color),
                    )
                    .child(close_btn),
            );
            group = group.child(tab_el);
        }
        group = group.child(titlebar_new_tab_button(dark, fg));
        center = center.child(group);
    }

    let backdrop_fill = if dark {
        oklcha(0.10, 0.004, 265.0, 0.55)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.62)
    };
    let backdrop_border = oklcha(0.5, 0.0, 0.0, 0.12);
    let backdrop = el()
        .key("titlebar-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .backdrop_blur(18.0)
        .fill(backdrop_fill)
        .border(1.0, backdrop_border)
        .opacity(if elevated { 1.0 } else { 0.0 })
        .opacity_motion(Curve::tween(0.2, Easing::EASE_OUT));
    let mut tb = el()
        .key("titlebar")
        .pin(Some(0.0), Some(0.0), None, None)
        .w_full()
        .h(TITLEBAR_H)
        .window_drag()
        .offset(0.0, if s.titlebar_hidden { -TITLEBAR_H } else { 0.0 })
        .offset_motion(Curve::tween(0.18, Easing::EASE_OUT))
        .child(backdrop)
        .child(center);
    let mut nav = row()
        .key("titlebar-nav")
        .no_window_drag()
        .pin(Some(leading + 10.0), Some(0.0), None, None)
        .h(TITLEBAR_H)
        .items_center()
        .gap(TITLEBAR_ICON_GAP);
    nav = nav.child(titlebar_icon_button(
        "nav-back",
        "Back",
        &BACK_ICON,
        s.can_go_back(),
        dark,
        fg,
        |s: &mut AppState, tx: &mut Tx| {
            s.navigate_history_back(tx);
        },
    ));
    if s.can_go_forward() {
        nav = nav.child(titlebar_icon_button(
            "nav-forward",
            "Forward",
            &FORWARD_ICON,
            true,
            dark,
            fg,
            |s: &mut AppState, tx: &mut Tx| {
                s.navigate_history_forward(tx);
            },
        ));
    }
    nav = nav.child(titlebar_icon_button(
        "nav-reload",
        "Reload album",
        &REFRESH_ICON,
        true,
        dark,
        fg,
        |s: &mut AppState, tx: &mut Tx| s.reload_album(tx),
    ));
    if show_home && let Some(parent) = s.parent_album_key() {
        nav = nav.child(titlebar_icon_button(
            "nav-up",
            "Up one album",
            &UP_ICON,
            true,
            dark,
            fg,
            move |s: &mut AppState, tx: &mut Tx| {
                s.navigate_breadcrumb(&parent, tx);
            },
        ));
    }
    if show_home {
        nav = nav.child(titlebar_icon_button(
            "nav-home",
            "Home",
            &HOME_ICON,
            true,
            dark,
            fg,
            |s: &mut AppState, tx: &mut Tx| s.navigate_breadcrumb("root", tx),
        ));
    }
    if s.tabs.len() <= 1 {
        nav = nav.child(titlebar_new_tab_button(dark, fg));
    }
    tb = tb.child(nav);
    if show_breadcrumbs {
        tb = tb.child(
            row()
                .key("titlebar-breadcrumbs")
                .pin(
                    Some(leading + 10.0 + nav_width + 6.0),
                    Some(0.0),
                    None,
                    None,
                )
                .h(TITLEBAR_H)
                .items_center()
                .child(breadcrumb_bar(s, dark, false)),
        );
    }
    let mut controls = row()
        .key("titlebar-controls")
        .pin(None, Some(0.0), Some(trailing + 10.0), None)
        .h(TITLEBAR_H)
        .items_center()
        .gap(8.0)
        .no_window_drag();
    if let Some(nested_switch) = nested_switch {
        controls = controls.child(nested_switch);
    }
    controls = controls.child(sort_btn).child(filter_btn).child(view_btn);
    tb = tb.child(controls);

    tb = tb.fill(oklcha(0.0, 0.0, 0.0, 0.0));
    tb.accepts_payload(|_s: &AppState, payload| payload.is::<TabDragPayload>())
        .on_payload_hover(|s: &mut AppState, hover, tx: &mut Tx| {
            if hover.over() {
                let target = s.tabs.len();
                if s.tab_drop_hover != Some(target) {
                    s.tab_drop_hover = Some(target);
                    tx.instant();
                }
            } else if hover.left() && s.tab_drop_hover.is_some() {
                s.tab_drop_hover = None;
                tx.instant();
            }
        })
        .on_payload_drop(|s: &mut AppState, payload, _point, tx: &mut Tx| {
            let Some(payload) = payload.downcast_ref::<TabDragPayload>() else {
                return;
            };
            s.tab_drop_hover = None;
            s.accept_tab_drop(payload, None, tx);
        })
}
