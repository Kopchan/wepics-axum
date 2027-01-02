use crate::*;

pub(crate) fn sort_panel(s: &AppState, dark: bool, accent: rune::Color) -> El {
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
    let panel_bg = menu_surface_bg(dark);
    let panel_border = menu_surface_border();
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let mut panel = col()
        .key("sort-panel")
        .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .anchored_fit("sort-button", Side::Bottom, Align::End, 8.0)
        .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .w(236.0)
        .padding(6.0)
        .gap(4.0)
        .radius(12.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35));
    let mut grid = col().w_full().gap(2.0);
    for row_start in (0..SORT_OPTIONS.len()).step_by(2) {
        let mut grid_row = row().w_full().gap(2.0);
        let last = (row_start + 2).min(SORT_OPTIONS.len());
        for (idx, option) in SORT_OPTIONS
            .iter()
            .enumerate()
            .skip(row_start)
            .take(last - row_start)
        {
            let label = option.label;
            let selected = idx == s.sort_idx;
            grid_row = grid_row.child(smooth_interactive(
                row()
                    .key(format!("sort-{idx}"))
                    .role("button")
                    .label(format!("Sort by {label}"))
                    .focusable(true)
                    .hit()
                    .h(30.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .px(7.0)
                    .center_y()
                    .gap(5.0)
                    .radius(7.0)
                    .fill(if selected { accent } else { transparent })
                    .hover_fill(if selected {
                        accent.brightness(1.08)
                    } else {
                        subtle_hover_fill(dark)
                    })
                    .press_fill(if selected {
                        accent.brightness(0.92)
                    } else {
                        subtle_press_fill(dark)
                    })
                    .hover_group()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.switch_sort(idx, tx))
                    .child(
                        rune::icon(
                            if selected {
                                &rune_kit::glyphs::CHECK_SMALL
                            } else {
                                &rune_kit::glyphs::DASH
                            },
                            10.0,
                        )
                        .color(if selected {
                            oklch(0.98, 0.0, 0.0)
                        } else {
                            transparent
                        })
                        .a11y_hidden(),
                    )
                    .child(
                        text(label)
                            .max_w(78.0)
                            .truncate()
                            .font(TextStyle::new(11.5, 550.0))
                            .color(if selected { oklch(0.98, 0.0, 0.0) } else { fg }),
                    ),
            ));
        }
        if last - row_start == 1 {
            grid_row = grid_row.child(el().grow(1.0).min_w(0.0));
        }
        grid = grid.child(grid_row);
    }
    panel = panel.child(grid);
    panel = panel.child(el().w_full().h(1.0).fill(oklcha(0.5, 0.0, 0.0, 0.14)));
    let random = SORT_OPTIONS[s.sort_idx].key == "random";
    let reversed = !random && s.sort_descending != SORT_OPTIONS[s.sort_idx].default_descending;
    let reverse_hover = if random {
        transparent
    } else if reversed {
        accent.brightness(1.08)
    } else {
        subtle_hover_fill(dark)
    };
    let reverse_press = if random {
        transparent
    } else if reversed {
        accent.brightness(0.92)
    } else {
        subtle_press_fill(dark)
    };
    panel = panel.child(smooth_interactive(
        row()
            .key("sort-reverse")
            .role("button")
            .label("Reverse sort direction")
            .focusable(!random)
            .hit()
            .h(28.0)
            .w_full()
            .px(9.0)
            .items_center()
            .justify_between()
            .radius(7.0)
            .fill(if reversed { accent } else { transparent })
            .hover_fill(reverse_hover)
            .press_fill(reverse_press)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if random {
                    return;
                }
                s.toggle_sort_reverse(tx);
            })
            .child(
                text("Reverse")
                    .font(TextStyle::new(11.5, 550.0))
                    .color(if reversed {
                        oklch(0.98, 0.0, 0.0)
                    } else if random {
                        muted
                    } else {
                        fg
                    }),
            )
            .child(
                text(if random {
                    "N/A"
                } else if reversed {
                    "active"
                } else {
                    "off"
                })
                .font(TextStyle::new(10.5, 500.0))
                .color(if reversed {
                    oklch(0.98, 0.0, 0.0)
                } else {
                    muted
                }),
            ),
    ));
    panel
}
