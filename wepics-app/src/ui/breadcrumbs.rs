use crate::*;

pub(crate) fn breadcrumb_bar(s: &AppState, dark: bool, floating: bool) -> El {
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
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let mut bar = row()
        .key("breadcrumbs")
        .h(if floating { 24.0 } else { 22.0 })
        .px(if floating { 8.0 } else { 0.0 })
        .gap(2.0)
        .items_center()
        .radius(if floating { 10.0 } else { 0.0 });
    if floating {
        bar = bar
            .backdrop_blur(16.0)
            .fill(if dark {
                oklcha(0.10, 0.004, 265.0, 0.55)
            } else {
                oklcha(0.98, 0.002, 265.0, 0.62)
            })
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.12));
    }
    for (index, crumb) in s.breadcrumbs.iter().enumerate() {
        let is_current = index + 1 == s.breadcrumbs.len();
        let key = crumb.key().to_string();
        let label_text = if crumb.label.trim().is_empty() {
            crumb.hash.clone()
        } else {
            crumb.label.clone()
        };
        if is_current {
            let nav_key = key.clone();
            let tab_key = key.clone();
            let window_key = key.clone();
            bar = bar.child(smooth_interactive(
                row()
                    .key(format!("breadcrumb-current-{index}"))
                    .no_window_drag()
                    .role("button")
                    .label(format!("Current album {label_text}"))
                    .focusable(true)
                    .hit()
                    .h(20.0)
                    .px(4.0)
                    .items_center()
                    .radius(5.0)
                    .fill(transparent)
                    .hover_fill(subtle_hover_fill(dark))
                    .press_fill(subtle_press_fill(dark))
                    .hover_group()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.navigate_breadcrumb(&nav_key, tx)
                    })
                    .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.open_album_new_tab(&tab_key, tx)
                    })
                    .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                        s.open_album_new_window(&window_key, tx)
                    })
                    .child(
                        text(label_text.clone())
                            .font(TextStyle::new(11.0, 650.0))
                            .color(fg)
                            .group_color(fg),
                    ),
            ));
        } else {
            let nav_key = key.clone();
            let tab_key = key.clone();
            let window_key = key.clone();
            let label = smooth_interactive(
                row()
                    .key(format!("breadcrumb-{index}"))
                    .no_window_drag()
                    .role("button")
                    .label(format!("Go to {label_text}"))
                    .focusable(true)
                    .hit()
                    .h(20.0)
                    .px(4.0)
                    .items_center()
                    .radius(5.0)
                    .fill(transparent)
                    .hover_fill(subtle_hover_fill(dark))
                    .press_fill(subtle_press_fill(dark))
                    .hover_group()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.navigate_breadcrumb(&nav_key, tx)
                    })
                    .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.open_album_new_tab(&tab_key, tx)
                    })
                    .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                        s.open_album_new_window(&window_key, tx)
                    })
                    .child(
                        text(label_text.clone())
                            .font(TextStyle::new(11.0, 500.0))
                            .color(muted)
                            .group_color(fg),
                    ),
            );
            bar = bar.child(label);
        }
        if crumb.has_children {
            let chevron_key = format!("breadcrumb-chevron-{index}");
            let open = s.breadcrumb_menu == Some(index);
            let chevron = smooth_interactive(
                row()
                    .key(chevron_key)
                    .no_window_drag()
                    .role("button")
                    .label(format!("Subalbums of {label_text}"))
                    .focusable(true)
                    .hit()
                    .size(16.0, 18.0)
                    .center()
                    .radius(4.0)
                    .fill(if open {
                        subtle_hover_fill(dark)
                    } else {
                        transparent
                    })
                    .hover_fill(subtle_hover_fill(dark))
                    .press_fill(subtle_press_fill(dark))
                    .hover_group()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.breadcrumb_menu = if s.breadcrumb_menu == Some(index) {
                            None
                        } else {
                            Some(index)
                        };
                        s.sort_open = false;
                        s.filter_open = false;
                        s.filter_resolution_open = false;
                        s.filter_ratio_open = false;
                        s.settings_open = false;
                        if let Some(until) = s.breadcrumb_reveal_until.as_mut() {
                            *until = Instant::now() + Duration::from_secs(3);
                        }
                        tx.animated();
                    })
                    .child(
                        rune::icon(&rune_kit::glyphs::CHEVRON_RIGHT, 10.0)
                            .color(if open { fg } else { muted })
                            .group_color(fg)
                            .a11y_hidden(),
                    ),
            );
            bar = bar.child(chevron);
        }
    }
    bar
}

pub(crate) fn breadcrumb_menu(s: &AppState, dark: bool) -> Option<El> {
    let index = s.breadcrumb_menu?;
    let crumb = s.breadcrumbs.get(index)?;
    if crumb.children.is_empty() {
        return None;
    }
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let mut list = col().w_full().gap(1.0);
    for (child_index, child) in crumb.children.iter().enumerate() {
        let key = child
            .alias
            .as_deref()
            .filter(|alias| !alias.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| child.hash.clone());
        let nav_key = key.clone();
        let tab_key = key.clone();
        let window_key = key.clone();
        let label = if child.label.trim().is_empty() {
            child.hash.clone()
        } else {
            child.label.clone()
        };
        list = list.child(smooth_interactive(
            row()
                .key(format!("breadcrumb-child-{index}-{child_index}"))
                .no_window_drag()
                .role("button")
                .label(format!("Open {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .w_full()
                .px(9.0)
                .items_center()
                .radius(6.0)
                .fill(oklcha(0.5, 0.0, 0.0, 0.0))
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
                        .max_w(190.0)
                        .truncate()
                        .font(TextStyle::new(11.5, 500.0))
                        .color(fg)
                        .group_color(fg),
                ),
        ));
    }
    Some(
        col()
            .key("breadcrumb-menu")
            .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .anchored_fit(
                format!("breadcrumb-chevron-{index}"),
                Side::Bottom,
                Align::Start,
                4.0,
            )
            .w(220.0)
            .radius(10.0)
            .backdrop_blur(18.0)
            .fill(panel_bg)
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
            .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
            .child(
                col()
                    .key("breadcrumb-menu-scroll")
                    .w_full()
                    .max_h(300.0)
                    .padding(5.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(list),
            ),
    )
}
