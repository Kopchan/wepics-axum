use crate::*;

pub(crate) fn capsule_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let make = |mode: LayoutMode, label: &'static str| {
        let active = s.mode == mode;
        smooth_interactive(
            row()
                .key(format!("mode-{label}"))
                .role("button")
                .label(format!("Layout: {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .px(13.0)
                .center()
                .radius(14.0)
                .fill(if active {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .hover_fill(if active {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if active {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .hover_group()
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.mode = mode;
                    s.session_dirty = true;
                })
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, 600.0))
                        .color(fg)
                        .group_color(fg),
                ),
        )
    };
    row()
        .key("mode-capsule")
        .h(34.0)
        .padding(3.0)
        .gap(2.0)
        .radius(17.0)
        .fill(track)
        .child(make(LayoutMode::Justified, "Justified"))
        .child(make(LayoutMode::Masonry, "Masonry"))
}


pub(crate) fn orientation_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let make = |orientation: Orientation, label: &'static str| {
        let active = s.orientation == orientation;
        smooth_interactive(
            row()
                .key(format!("orientation-{label}"))
                .role("button")
                .label(format!("Orientation: {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .px(13.0)
                .center()
                .radius(14.0)
                .fill(if active {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .hover_fill(if active {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if active {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .hover_group()
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.orientation = orientation;
                    s.session_dirty = true;
                })
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, 600.0))
                        .color(fg)
                        .group_color(fg),
                ),
        )
    };
    row()
        .key("orientation-capsule")
        .h(34.0)
        .padding(3.0)
        .gap(2.0)
        .radius(17.0)
        .fill(track)
        .child(make(Orientation::Vertical, "Vertical"))
        .child(make(Orientation::Horizontal, "Horizontal"))
}


pub(crate) fn fit_mode_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let make = |fit: FitMode, label: &'static str| {
        let active = s.fit_mode == fit;
        smooth_interactive(
            row()
                .key(format!("fit-{label}"))
                .role("button")
                .label(format!("Size mode: {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .px(13.0)
                .center()
                .radius(14.0)
                .fill(if active {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .hover_fill(if active {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if active {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .hover_group()
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.fit_mode = fit;
                    s.session_dirty = true;
                })
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, 600.0))
                        .color(fg)
                        .group_color(fg),
                ),
        )
    };
    row()
        .key("fit-capsule")
        .h(34.0)
        .padding(3.0)
        .gap(2.0)
        .radius(17.0)
        .fill(track)
        .child(make(FitMode::FillWindow, "Fill window"))
        .child(make(FitMode::StrictSize, "Strict size"))
}


pub(crate) fn backdrop_toggle(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.55)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let options = [
        (WindowBackdrop::Mica, "Mica"),
        (WindowBackdrop::MicaAlt, "Mica Alt"),
        (WindowBackdrop::Acrylic, "Acrylic"),
        (WindowBackdrop::None, "Off"),
    ];
    let mut row_el = row()
        .key("backdrop-capsule")
        .h(34.0)
        .padding(3.0)
        .gap(2.0)
        .radius(17.0)
        .fill(track);
    for (wb, label) in options {
        let active = s.window_backdrop == wb;
        row_el = row_el.child(smooth_interactive(
            row()
                .key(format!("backdrop-{label}"))
                .role("button")
                .label(format!("Window backdrop: {label}"))
                .focusable(true)
                .hit()
                .h(28.0)
                .px(8.0)
                .center()
                .radius(14.0)
                .fill(if active {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                })
                .hover_fill(if active {
                    accent.brightness(1.08)
                } else {
                    subtle_hover_fill(dark)
                })
                .press_fill(if active {
                    accent.brightness(0.92)
                } else {
                    subtle_press_fill(dark)
                })
                .hover_group()
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.window_backdrop = wb;
                    s.session_dirty = true;
                    tx.set_window_backdrop(wb);
                })
                .child(
                    text(label)
                        .font(TextStyle::new(11.5, 600.0))
                        .color(fg)
                        .group_color(fg),
                ),
        ));
    }
    row_el
}


pub(crate) fn card_size_step_button(
    dark: bool,
    key: &str,
    symbol: &'static str,
    label: &'static str,
    delta: f32,
) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    smooth_interactive(
        row()
            .key(key.to_string())
            .no_window_drag()
            .role("button")
            .label(label)
            .focusable(true)
            .hit()
            .size(24.0, 24.0)
            .center()
            .fill(oklcha(0.5, 0.0, 0.0, 0.0))
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.step_card_size(delta, tx))
            .child(text(symbol).font(TextStyle::new(13.0, 650.0)).color(fg)),
    )
}


pub(crate) fn card_size_value_control(s: &AppState, dark: bool) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let focus_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.16)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.10)
    };
    let input_bg = if s.card_size_edit.focused {
        focus_fill
    } else {
        transparent
    };
    let input_hover_bg = if s.card_size_edit.focused {
        focus_fill
    } else {
        subtle_hover_fill(dark)
    };
    let input = text_input(&s.card_size_edit, TextStyle::new(11.5, 600.0))
        .key("card-size-input")
        .label("Card size value")
        .single_line()
        .max_len(4)
        .w(44.0)
        .h(24.0)
        .px(4.0)
        .align(Align::Center)
        .align_y(Align::Center)
        .color(fg)
        .fill(input_bg)
        .hover_fill(input_hover_bg)
        .on_edit(|s: &mut AppState| &mut s.card_size_edit)
        .on_input_key(
            |_s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx| match &ev.key {
                Key::Text(text) if !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt) => {
                    !text.chars().all(|ch| ch.is_ascii_digit())
                }
                _ => false,
            },
        )
        .on_input_paste(
            |s: &mut AppState, content: &rune::ClipboardContent, _tx: &mut Tx| {
                let digits: String = content
                    .text()
                    .chars()
                    .filter(|ch| ch.is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    let current = s.card_size_edit.text.clone();
                    let (start, end) = s.card_size_edit.range();
                    let mut next = String::with_capacity(current.len() + digits.len());
                    next.push_str(&current[..start]);
                    next.push_str(&digits);
                    next.push_str(&current[end..]);
                    let next: String = next.chars().take(4).collect();
                    let caret = (start + digits.chars().count()).min(next.len());
                    s.card_size_edit.text = next;
                    s.card_size_edit.set_caret(caret);
                }
                true
            },
        )
        .on_submit(|s: &mut AppState, tx: &mut Tx| {
            s.commit_card_size_input(tx);
            tx.instant();
        })
        .on_focus_change(|s: &mut AppState, focused: bool, tx: &mut Tx| {
            if !focused {
                s.commit_card_size_input(tx);
                tx.instant();
            }
        });
    row()
        .key("card-size-value")
        .h(24.0)
        .items_center()
        .radius(6.0)
        .border(1.0, oklcha(0.5, 0.0, 0.0, 0.18))
        .clip_rounded(6.0)
        .child(card_size_step_button(
            dark,
            "card-size-minus",
            "-",
            "Decrease card size",
            -CARD_BUTTON_STEP,
        ))
        .child(input)
        .child(card_size_step_button(
            dark,
            "card-size-plus",
            "+",
            "Increase card size",
            CARD_BUTTON_STEP,
        ))
}


pub(crate) fn settings_panel(s: &AppState, dark: bool, accent: rune::Color) -> El {
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let panel_border = menu_surface_border();
    let mut kit = rune_kit::Kit::neutral(dark);
    kit.c.bg_accent = accent;
    kit.c.text_accent = accent;
    kit.c.icon_accent = accent;
    kit.c.border_focus = accent;
    let slider = rune_kit::Slider::new("card-size", s.target_size)
        .range(CARD_MIN_SIZE..=CARD_MAX_SIZE)
        .step(CARD_SLIDER_STEP)
        .label("Card size")
        .hide_label()
        .value_text(format!("{:.0} px", s.target_size))
        .fill()
        .on_change(|s: &mut AppState, value: f32, _done: bool| {
            s.set_card_size(value);
        })
        .build(&kit)
        .w_full();
    let card_size_show_control = s.card_size_hover || s.card_size_edit.focused;
    let mut card_size_value_slot = row()
        .key("card-size-value-slot")
        .w(100.0)
        .h(24.0)
        .items_center()
        .justify_end();
    if card_size_show_control {
        card_size_value_slot = card_size_value_slot.child(card_size_value_control(s, dark));
    } else {
        card_size_value_slot = card_size_value_slot.child(
            text(format!("{:.0} px", s.target_size))
                .font(TextStyle::new(11.5, 600.0))
                .color(fg),
        );
    }
    card_size_value_slot =
        card_size_value_slot.on_hover_change(|s: &mut AppState, inside: bool, tx: &mut Tx| {
            if s.card_size_hover != inside {
                s.card_size_hover = inside;
                tx.instant();
            }
        });
    let card_size_header = row()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            text("Card size")
                .font(TextStyle::new(11.5, 550.0))
                .color(fg),
        )
        .child(card_size_value_slot);
    let debug_switch = smooth_interactive(
        row()
            .key("debug-toggle")
            .role("switch")
            .label("Debug")
            .checked(s.show_debug)
            .focusable(true)
            .hit()
            .size(38.0, 22.0)
            .radius(11.0)
            .fill(if s.show_debug {
                accent
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.28)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.20)
            })
            .hover_fill(if s.show_debug {
                accent.brightness(1.08)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.40)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.30)
            })
            .press_fill(if s.show_debug {
                accent.brightness(0.92)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.50)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.38)
            })
            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                s.toggle_debug();
            })
            .child(
                el().absolute(if s.show_debug { 18.0 } else { 2.0 }, 2.0)
                    .size(18.0, 18.0)
                    .radius(9.0)
                    .fill(oklch(1.0, 0.0, 0.0)),
            ),
    );
    let debug_row = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(text("Debug").font(TextStyle::new(11.5, 550.0)).color(fg))
        .child(debug_switch);
    col()
        .key("settings-panel")
        .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .anchored_fit("view-button", Side::Bottom, Align::End, 8.0)
        .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .w(292.0)
        .padding(14.0)
        .gap(10.0)
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
        .child(
            text("View settings")
                .font(TextStyle::new(13.0, 650.0))
                .color(fg),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(card_size_header)
                .child(slider),
        )
        .child(text("Layout").font(TextStyle::new(11.5, 550.0)).color(fg))
        .child(capsule_toggle(s, dark, accent))
        .child(
            text("Orientation")
                .font(TextStyle::new(11.5, 550.0))
                .color(fg),
        )
        .child(orientation_toggle(s, dark, accent))
        .child(
            text("Size mode")
                .font(TextStyle::new(11.5, 550.0))
                .color(fg),
        )
        .child(fit_mode_toggle(s, dark, accent))
        .child(
            text("Window background")
                .font(TextStyle::new(11.5, 550.0))
                .color(fg),
        )
        .child(backdrop_toggle(s, dark, accent))
        .child(debug_row)
}
