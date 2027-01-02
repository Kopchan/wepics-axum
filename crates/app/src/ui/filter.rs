use crate::*;

pub const FILTER_EDIT_COUNT: usize = 18;


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FilterNumberField {
    SizeMin = 0,
    SizeMax = 1,
    MpMin = 2,
    MpMax = 3,
    WidthMin = 4,
    WidthMax = 5,
    HeightMin = 6,
    HeightMax = 7,
    LongSideMin = 8,
    LongSideMax = 9,
    ShortSideMin = 10,
    ShortSideMax = 11,
    RatioMin = 12,
    RatioMax = 13,
    ProportionWidthMin = 14,
    ProportionWidthMax = 15,
    ProportionHeightMin = 16,
    ProportionHeightMax = 17,
}


impl FilterNumberField {
    pub(crate) const ALL: [Self; FILTER_EDIT_COUNT] = [
        Self::SizeMin,
        Self::SizeMax,
        Self::MpMin,
        Self::MpMax,
        Self::WidthMin,
        Self::WidthMax,
        Self::HeightMin,
        Self::HeightMax,
        Self::LongSideMin,
        Self::LongSideMax,
        Self::ShortSideMin,
        Self::ShortSideMax,
        Self::RatioMin,
        Self::RatioMax,
        Self::ProportionWidthMin,
        Self::ProportionWidthMax,
        Self::ProportionHeightMin,
        Self::ProportionHeightMax,
    ];

    pub(crate) fn is_high(self) -> bool {
        matches!(
            self,
            Self::SizeMax
                | Self::MpMax
                | Self::WidthMax
                | Self::HeightMax
                | Self::LongSideMax
                | Self::ShortSideMax
                | Self::RatioMax
                | Self::ProportionWidthMax
                | Self::ProportionHeightMax
        )
    }

    pub(crate) fn has_infinity(self) -> bool {
        matches!(
            self,
            Self::SizeMax
                | Self::MpMax
                | Self::WidthMax
                | Self::HeightMax
                | Self::LongSideMax
                | Self::ShortSideMax
                | Self::RatioMax
        )
    }

    pub(crate) fn bounds(self) -> (f32, f32) {
        match self {
            Self::SizeMin | Self::SizeMax => (0.0, SIZE_MAX_MB),
            Self::MpMin | Self::MpMax => (0.0, MEGAPIXELS_MAX),
            Self::WidthMin
            | Self::WidthMax
            | Self::HeightMin
            | Self::HeightMax
            | Self::LongSideMin
            | Self::LongSideMax
            | Self::ShortSideMin
            | Self::ShortSideMax => (0.0, PIXELS_MAX),
            Self::RatioMin | Self::RatioMax => (0.0, RATIO_MAX),
            Self::ProportionWidthMin
            | Self::ProportionWidthMax
            | Self::ProportionHeightMin
            | Self::ProportionHeightMax => (PROPORTION_MIN, PROPORTION_MAX),
        }
    }

    pub(crate) fn step(self) -> f32 {
        match self {
            Self::RatioMin | Self::RatioMax => 0.01,
            Self::ProportionWidthMin
            | Self::ProportionWidthMax
            | Self::ProportionHeightMin
            | Self::ProportionHeightMax => PROPORTION_STEP,
            _ => 1.0,
        }
    }

    pub(crate) fn value(self, filters: &FilterState) -> f32 {
        match self {
            Self::SizeMin => filters.size_min_mb,
            Self::SizeMax => filters.size_max_mb,
            Self::MpMin => filters.megapixels_min,
            Self::MpMax => filters.megapixels_max,
            Self::WidthMin => filters.width_min,
            Self::WidthMax => filters.width_max,
            Self::HeightMin => filters.height_min,
            Self::HeightMax => filters.height_max,
            Self::LongSideMin => filters.resolution_min,
            Self::LongSideMax => filters.resolution_max,
            Self::ShortSideMin => filters.short_side_min,
            Self::ShortSideMax => filters.short_side_max,
            Self::RatioMin => filters.ratio_min,
            Self::RatioMax => filters.ratio_max,
            Self::ProportionWidthMin => filters.proportion_width_range().0,
            Self::ProportionWidthMax => filters.proportion_width_range().1,
            Self::ProportionHeightMin => filters.proportion_height_range().0,
            Self::ProportionHeightMax => filters.proportion_height_range().1,
        }
    }

    pub(crate) fn display(self, filters: &FilterState) -> String {
        let value = self.value(filters);
        let (_, max) = self.bounds();
        if self.has_infinity() && value >= max - 0.0001 {
            return "∞".to_string();
        }
        match self {
            Self::SizeMin | Self::SizeMax | Self::WidthMin | Self::WidthMax
            | Self::HeightMin | Self::HeightMax | Self::LongSideMin | Self::LongSideMax
            | Self::ShortSideMin | Self::ShortSideMax => format!("{}", value.round() as i64),
            Self::MpMin | Self::MpMax => format_number(f64::from(value), 1),
            Self::RatioMin | Self::RatioMax => format_number(f64::from(value), 2),
            Self::ProportionWidthMin
            | Self::ProportionWidthMax
            | Self::ProportionHeightMin
            | Self::ProportionHeightMax => format_proportion(value),
        }
    }

    pub(crate) fn set(self, filters: &mut FilterState, value: f32) {
        let (min, max) = self.bounds();
        let value = if value.is_finite() {
            value.clamp(min, max)
        } else {
            min
        };
        match self {
            Self::SizeMin => {
                filters.size_min_mb = value.round().min(filters.size_max_mb);
            }
            Self::SizeMax => {
                filters.size_max_mb = value.round().max(filters.size_min_mb);
            }
            Self::MpMin => {
                let value = (value * 10.0).round() / 10.0;
                filters.megapixels_min = value.min(filters.megapixels_max);
            }
            Self::MpMax => {
                let value = (value * 10.0).round() / 10.0;
                filters.megapixels_max = value.max(filters.megapixels_min);
            }
            Self::WidthMin => filters.width_min = value.round().min(filters.width_max),
            Self::WidthMax => filters.width_max = value.round().max(filters.width_min),
            Self::HeightMin => filters.height_min = value.round().min(filters.height_max),
            Self::HeightMax => filters.height_max = value.round().max(filters.height_min),
            Self::LongSideMin => filters.resolution_min = value.round().min(filters.resolution_max),
            Self::LongSideMax => filters.resolution_max = value.round().max(filters.resolution_min),
            Self::ShortSideMin => {
                filters.short_side_min = value.round().min(filters.short_side_max)
            }
            Self::ShortSideMax => {
                filters.short_side_max = value.round().max(filters.short_side_min)
            }
            Self::RatioMin => {
                let value = (value * 100.0).round() / 100.0;
                filters.ratio_min = value.min(filters.ratio_max);
            }
            Self::RatioMax => {
                let value = (value * 100.0).round() / 100.0;
                filters.ratio_max = value.max(filters.ratio_min);
            }
            Self::ProportionWidthMin => {
                let value = snap_proportion(value);
                let high = filters.proportion_width_range().1;
                filters.proportion_width = value.min(high);
                filters.proportion_width_high = Some(high);
                collapse_proportion(&mut filters.proportion_height, &mut filters.proportion_height_high);
            }
            Self::ProportionWidthMax => {
                let value = snap_proportion(value);
                let low = filters.proportion_width_range().0;
                filters.proportion_width = low;
                filters.proportion_width_high = Some(value.max(low));
                collapse_proportion(&mut filters.proportion_height, &mut filters.proportion_height_high);
            }
            Self::ProportionHeightMin => {
                let value = snap_proportion(value);
                let high = filters.proportion_height_range().1;
                filters.proportion_height = value.min(high);
                filters.proportion_height_high = Some(high);
                collapse_proportion(&mut filters.proportion_width, &mut filters.proportion_width_high);
            }
            Self::ProportionHeightMax => {
                let value = snap_proportion(value);
                let low = filters.proportion_height_range().0;
                filters.proportion_height = low;
                filters.proportion_height_high = Some(value.max(low));
                collapse_proportion(&mut filters.proportion_width, &mut filters.proportion_width_high);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FilterAxis {
    Width,
    Height,
    LongSide,
    ShortSide,
}

pub(crate) fn filter_kit(dark: bool, accent: rune::Color) -> rune_kit::Kit {
    let mut kit = rune_kit::Kit::neutral(dark);
    kit.c.bg_accent = accent;
    kit.c.text_accent = accent;
    kit.c.icon_accent = accent;
    kit.c.border_focus = accent;
    kit
}


pub(crate) fn filter_section_label(title: &str, fg: rune::Color) -> El {
    row()
        .w_full()
        .justify_center()
        .h(18.0)
        .child(
            text(title)
                .font(TextStyle::new(11.5, 650.0))
                .color(fg),
        )
}


pub(crate) fn filter_divider() -> El {
    el().w_full().h(1.0).fill(oklcha(0.5, 0.0, 0.0, 0.12))
}


pub(crate) fn filter_switch(
    key: String,
    label: String,
    checked: bool,
    dark: bool,
    accent: rune::Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    smooth_interactive(
        row()
            .key(key)
            .role("switch")
            .label(label)
            .checked(checked)
            .focusable(true)
            .hit()
            .w(36.0)
            .h(20.0)
            .radius(10.0)
            .fill(if checked {
                accent
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.28)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.20)
            })
            .hover_fill(if checked {
                accent.brightness(1.08)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.40)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.30)
            })
            .press_fill(if checked {
                accent.brightness(0.92)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.50)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.38)
            })
            .on_press(on_press)
            .child(
                el().absolute(if checked { 18.0 } else { 2.0 }, 2.0)
                    .size(16.0, 16.0)
                    .radius(8.0)
                    .fill(oklch(1.0, 0.0, 0.0)),
            ),
    )
}


pub(crate) fn filter_step_button(
    dark: bool,
    fg: rune::Color,
    field: FilterNumberField,
    symbol: &'static str,
    label: &'static str,
    delta: f32,
) -> El {
    smooth_interactive(
        row()
            .key(format!("filter-step-{:?}-{symbol}", field))
            .no_window_drag()
            .role("button")
            .label(label)
            .focusable(true)
            .hit()
            .size(22.0, 22.0)
            .center()
            .fill(oklcha(0.5, 0.0, 0.0, 0.0))
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.step_filter_number(field, delta, tx);
            })
            .child(text(symbol).font(TextStyle::new(13.0, 650.0)).color(fg)),
    )
}


pub(crate) fn filter_number_control(
    s: &AppState,
    dark: bool,
    fg: rune::Color,
    field: FilterNumberField,
    value_label: &'static str,
) -> El {
    let edit = &s.filter_edits[field as usize];
    let input = text_input(edit, TextStyle::new(11.0, 600.0))
        .key(format!("filter-number-{:?}", field))
        .label(value_label)
        .single_line()
        .max_len(6)
        .w(38.0)
        .h(22.0)
        .px(2.0)
        .align(Align::Center)
        .align_y(Align::Center)
        .color(fg)
        .fill(oklcha(0.5, 0.0, 0.0, 0.0))
        .on_edit(move |s: &mut AppState| s.filter_edit_mut(field))
        .on_input_key(|_s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx| match &ev.key {
            Key::Text(text) if !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt) => !text
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == '∞'),
            _ => false,
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| s.commit_filter_edit(field, tx))
        .on_focus_change(move |s: &mut AppState, focused: bool, tx: &mut Tx| {
            if !focused {
                s.commit_filter_edit(field, tx);
            }
        });
    row()
        .h(24.0)
        .items_center()
        .gap(4.0)
        .child(
            row()
                .key(format!("filter-number-box-{:?}", field))
                .h(24.0)
                .items_center()
                .radius(6.0)
                .border(1.0, oklcha(0.5, 0.0, 0.0, 0.18))
                .clip_rounded(6.0)
                .child(filter_step_button(
                    dark,
                    fg,
                    field,
                    "-",
                    "Decrease value",
                    -1.0,
                ))
                .child(input)
                .child(filter_step_button(
                    dark,
                    fg,
                    field,
                    "+",
                    "Increase value",
                    1.0,
                )),
        )
}


pub(crate) fn filter_range_value_slot(
    s: &AppState,
    dark: bool,
    fg: rune::Color,
    muted: rune::Color,
    field: FilterNumberField,
    value_text: String,
    is_low: bool,
) -> El {
    let focused = s.filter_edits[field as usize].focused;
    let show_input = s.filter_hover_number == Some(field) || focused;
    let mut slot = row()
        .key(format!("filter-value-slot-{:?}", field))
        .w(128.0)
        .h(26.0)
        .items_center();
    slot = if is_low {
        slot.justify_start()
    } else {
        slot.justify_end()
    };
    if show_input {
        slot = slot.child(filter_number_control(
            s,
            dark,
            fg,
            field,
            if is_low {
                "Minimum value"
            } else {
                "Maximum value"
            },
        ));
    } else {
        slot = slot.child(
            text(value_text)
                .font(TextStyle::new(if is_low { 10.5 } else { 11.0 }, if is_low { 500.0 } else { 600.0 }))
                .color(if is_low { muted } else { fg }),
        );
    }
    slot.on_hover_change(move |s: &mut AppState, inside: bool, tx: &mut Tx| {
        let changed = if inside {
            if s.filter_hover_number != Some(field) {
                s.filter_hover_number = Some(field);
                true
            } else {
                false
            }
        } else if s.filter_hover_number == Some(field) {
            s.filter_hover_number = None;
            true
        } else {
            false
        };
        if changed {
            tx.instant();
        }
    })
}


#[allow(clippy::too_many_arguments)]
pub(crate) fn filter_range_slider(
    s: &AppState,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    muted: rune::Color,
    key: &'static str,
    low_label_text: &'static str,
    high_label_text: &'static str,
    low: f32,
    high: f32,
    max: f32,
    log_min: f32,
    curve: f32,
    number_fields: Option<(FilterNumberField, FilterNumberField)>,
) -> El {
    let low_pos = log_position(low, max, log_min, curve);
    let high_pos = log_position(high, max, log_min, curve);
    let kit = filter_kit(dark, accent);
    let low_text = if key.contains("ratio") {
        format_ratio_label(low)
    } else if key.contains("size") {
        format_size_label(low)
    } else if key.contains("megapixels") {
        format_megapixels_label(low)
    } else {
        format_pixels_label(low)
    };
    let high_text = if high >= max - 0.0001 {
        "∞".to_string()
    } else if key.contains("ratio") {
        format_ratio_label(high)
    } else if key.contains("size") {
        format_size_label(high)
    } else if key.contains("megapixels") {
        format_megapixels_label(high)
    } else {
        format_pixels_label(high)
    };
    let slider = rune_kit::RangeSlider::new(key, low_pos, high_pos)
        .range(0.0..=1000.0)
        .step(1.0)
        .min_gap(0.0)
        .hide_label()
        .label(key)
        .low_label(low_label_text)
        .high_label(high_label_text)
        .low_value_text(low_text.clone())
        .high_value_text(high_text.clone())
        .fill()
        .control_size(rune_kit::ControlSize::Small)
        .on_change_tx(move |s: &mut AppState, handle, position, done, tx| {
            let is_low = matches!(handle, rune_kit::RangeHandle::Low);
            match key {
                "filter-size-slider" => s.set_filter_size(
                    is_low,
                    log_value(position, is_low, SIZE_MAX_MB, 1.0, 1.0),
                ),
                "filter-megapixels-slider" => s.set_filter_megapixels(
                    is_low,
                    log_value(position, is_low, MEGAPIXELS_MAX, 0.01, 1.2),
                ),
                "filter-width-slider" => s.set_filter_axis(
                    FilterAxis::Width,
                    is_low,
                    log_value(position, is_low, PIXELS_MAX, 1.0, 1.0),
                ),
                "filter-height-slider" => s.set_filter_axis(
                    FilterAxis::Height,
                    is_low,
                    log_value(position, is_low, PIXELS_MAX, 1.0, 1.0),
                ),
                "filter-longside-slider" => s.set_filter_axis(
                    FilterAxis::LongSide,
                    is_low,
                    log_value(position, is_low, PIXELS_MAX, 1.0, 1.0),
                ),
                "filter-shortside-slider" => s.set_filter_axis(
                    FilterAxis::ShortSide,
                    is_low,
                    log_value(position, is_low, PIXELS_MAX, 1.0, 1.0),
                ),
                "filter-ratio-slider" => s.set_filter_ratio(
                    is_low,
                    log_value(position, is_low, RATIO_MAX, 0.01, 1.0),
                ),
                _ => {}
            }
            if done {
                s.apply_filter_change(tx);
            } else {
                s.sync_filter_edits();
                tx.instant();
            }
        })
        .build(&kit);
    let low_slot = if let Some((low_field, _)) = number_fields {
        filter_range_value_slot(s, dark, fg, muted, low_field, low_text, true)
    } else {
        row()
            .h(26.0)
            .items_center()
            .justify_start()
            .child(
                text(low_text)
                    .font(TextStyle::new(10.0, 500.0))
                    .color(muted),
            )
    };
    let high_slot = if let Some((_, high_field)) = number_fields {
        filter_range_value_slot(s, dark, fg, muted, high_field, high_text, false)
    } else {
        row()
            .h(26.0)
            .items_center()
            .justify_end()
            .child(
                text(high_text)
                    .font(TextStyle::new(10.5, 550.0))
                    .color(fg),
            )
    };
    col()
        .w_full()
        .gap(1.0)
        .child(slider)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(low_slot)
                .child(high_slot),
        )
}


pub(crate) fn filter_proportion_slider(
    s: &AppState,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    muted: rune::Color,
    numerator: bool,
) -> El {
    let (low, high) = if numerator {
        s.filters.proportion_width_range()
    } else {
        s.filters.proportion_height_range()
    };
    let slider_key = if numerator {
        "filter-proportion-numerator"
    } else {
        "filter-proportion-denominator"
    };
    let kit = filter_kit(dark, accent);
    let slider = rune_kit::RangeSlider::new(slider_key, low, high)
        .range(PROPORTION_MIN..=PROPORTION_MAX)
        .step(PROPORTION_STEP)
        .min_gap(0.0)
        .hide_label()
        .label(if numerator {
            "Proportion numerator"
        } else {
            "Proportion denominator"
        })
        .low_label(if numerator {
            "Minimum numerator"
        } else {
            "Minimum denominator"
        })
        .high_label(if numerator {
            "Maximum numerator"
        } else {
            "Maximum denominator"
        })
        .low_value_text(format_proportion(low))
        .high_value_text(format_proportion(high))
        .fill()
        .control_size(rune_kit::ControlSize::Small)
        .on_change_tx(move |s: &mut AppState, handle, value, done, tx| {
            let value = snap_proportion(value);
            let is_low = matches!(handle, rune_kit::RangeHandle::Low);
            if numerator {
                if is_low {
                    let high = s.filters.proportion_width_range().1;
                    s.filters.proportion_width = value.min(high);
                    s.filters.proportion_width_high = Some(high);
                } else {
                    let low = s.filters.proportion_width_range().0;
                    s.filters.proportion_width = low;
                    s.filters.proportion_width_high = Some(value.max(low));
                }
                collapse_proportion(
                    &mut s.filters.proportion_height,
                    &mut s.filters.proportion_height_high,
                );
            } else {
                if is_low {
                    let high = s.filters.proportion_height_range().1;
                    s.filters.proportion_height = value.min(high);
                    s.filters.proportion_height_high = Some(high);
                } else {
                    let low = s.filters.proportion_height_range().0;
                    s.filters.proportion_height = low;
                    s.filters.proportion_height_high = Some(value.max(low));
                }
                collapse_proportion(
                    &mut s.filters.proportion_width,
                    &mut s.filters.proportion_width_high,
                );
            }
            if done {
                s.apply_filter_change(tx);
            } else {
                s.sync_filter_edits();
                tx.instant();
            }
        })
        .build(&kit);
    let low_field = if numerator {
        FilterNumberField::ProportionWidthMin
    } else {
        FilterNumberField::ProportionHeightMin
    };
    let high_field = if numerator {
        FilterNumberField::ProportionWidthMax
    } else {
        FilterNumberField::ProportionHeightMax
    };
    col()
        .w_full()
        .gap(1.0)
        .child(
            row().w_full().px(2.0).child(
                text(if numerator { "Numerator" } else { "Denominator" })
                    .font(TextStyle::new(10.0, 500.0))
                    .color(muted),
            ),
        )
        .child(slider)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(filter_range_value_slot(
                    s,
                    dark,
                    fg,
                    muted,
                    low_field,
                    format_proportion(low),
                    true,
                ))
                .child(filter_range_value_slot(
                    s,
                    dark,
                    fg,
                    muted,
                    high_field,
                    format_proportion(high),
                    false,
                )),
        )
}


#[allow(clippy::too_many_arguments)]
pub(crate) fn filter_rating_policy_button(
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    muted: rune::Color,
    key: String,
    label: &'static str,
    aria_label: &'static str,
    selected: bool,
    accent_selected: bool,
) -> El {
    let gray_fill = if dark {
        oklcha(0.8, 0.0, 0.0, 0.22)
    } else {
        oklcha(0.3, 0.0, 0.0, 0.16)
    };
    let gray_hover = if dark {
        oklcha(0.8, 0.0, 0.0, 0.30)
    } else {
        oklcha(0.3, 0.0, 0.0, 0.24)
    };
    let gray_press = if dark {
        oklcha(0.8, 0.0, 0.0, 0.36)
    } else {
        oklcha(0.3, 0.0, 0.0, 0.30)
    };
    let fill = if selected {
        if accent_selected {
            accent
        } else {
            gray_fill
        }
    } else {
        oklcha(0.5, 0.0, 0.0, 0.0)
    };
    let hover_fill = if selected {
        if accent_selected {
            accent.brightness(1.08)
        } else {
            gray_hover
        }
    } else {
        subtle_hover_fill(dark)
    };
    let press_fill = if selected {
        if accent_selected {
            accent.brightness(0.92)
        } else {
            gray_press
        }
    } else {
        subtle_press_fill(dark)
    };
    smooth_interactive(
        row()
            .key(key)
            .role("radio")
            .label(aria_label)
            .checked(selected)
            .focusable(true)
            .hit()
            .h(22.0)
            .px(6.0)
            .center()
            .radius(6.0)
            .fill(fill)
            .hover_fill(hover_fill)
            .press_fill(press_fill)
            .child(
                text(label)
                    .font(TextStyle::new(10.0, 600.0))
                    .color(if selected {
                        if accent_selected {
                            oklch(0.98, 0.0, 0.0)
                        } else {
                            fg
                        }
                    } else {
                        muted
                    }),
            ),
    )
}


#[allow(clippy::too_many_arguments)]
pub(crate) fn filter_rating_row(
    _s: &AppState,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    muted: rune::Color,
    code: &str,
    display: &str,
    current: RatingPolicy,
    effective: RatingPolicy,
) -> El {
    let track = if dark {
        oklcha(0.04, 0.0, 0.0, 0.45)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    };
    let code_owned = code.to_string();
    let mut segment = row()
        .key(format!("filter-rating-{code}"))
        .h(24.0)
        .padding(2.0)
        .gap(1.0)
        .radius(7.0)
        .fill(track);
    let mut options = Vec::with_capacity(4);
    if current != RatingPolicy::Default {
        options.push((RatingPolicy::Default, "Default", "Default age-rating policy"));
    }
    options.extend([
        (RatingPolicy::Show, "Show", "Show media"),
        (RatingPolicy::Blur, "Blur", "Blur media until held"),
        (RatingPolicy::Hide, "Hide", "Hide media from server requests"),
    ]);
    for (policy, label, aria) in options {
        let selected = if current == RatingPolicy::Default {
            policy != RatingPolicy::Default && policy == effective
        } else {
            policy == current
        };
        let accent_selected = selected && current != RatingPolicy::Default;
        let mut button = filter_rating_policy_button(
            dark,
            accent,
            fg,
            muted,
            format!("filter-rating-{code}-{:?}", policy),
            label,
            aria,
            selected,
            accent_selected,
        );
        if code_owned.is_empty() {
            button = button.on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.set_unrated_policy(policy, tx);
            });
        } else {
            let code_click = code_owned.clone();
            button = button.on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.set_rating_policy(&code_click, policy, tx);
            });
        }
        segment = segment.child(button);
    }
    row()
        .w_full()
        .h(28.0)
        .items_center()
        .justify_between()
        .child(text(display).font(TextStyle::new(11.0, 600.0)).color(fg))
        .child(segment)
}


#[allow(clippy::too_many_arguments)]
pub(crate) fn filter_choice_trigger(
    _s: &AppState,
    dark: bool,
    _fg: rune::Color,
    muted: rune::Color,
    key: &'static str,
    label: &'static str,
    open: bool,
    child: El,
) -> El {
    smooth_interactive(
        row()
            .key(key)
            .no_window_drag()
            .role("button")
            .label(label)
            .focusable(true)
            .hit()
            .w_full()
            .h(32.0)
            .px(9.0)
            .items_center()
            .justify_between()
            .radius(8.0)
            .fill(if open {
                subtle_hover_fill(dark)
            } else if dark {
                oklcha(0.5, 0.0, 0.0, 0.14)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.08)
            })
            .hover_fill(subtle_hover_fill(dark))
            .press_fill(subtle_press_fill(dark))
            .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
            .child(child)
            .child(
                text(if open { "▴" } else { "▾" })
                    .font(TextStyle::new(11.0, 600.0))
                    .color(muted),
            ),
    )
}


pub(crate) fn filter_resolution_option_content(
    preset: &'static filters::ResolutionPreset,
    fg: rune::Color,
    muted: rune::Color,
) -> El {
    let mut main = row().items_center().gap(5.0).min_w(0.0);
    let name_max_w = if preset.width > 0 && preset.height > 0 {
        130.0
    } else {
        230.0
    };
    main = main.child(
        text(preset.name)
            .max_w(name_max_w)
            .truncate()
            .font(TextStyle::new(11.0, 550.0))
            .color(fg),
    );
    if let Some(badge) = preset.badge {
        main = main.child(
            row()
                .px(5.0)
                .h(16.0)
                .items_center()
                .radius(5.0)
                .fill(oklcha(0.5, 0.0, 0.0, 0.16))
                .child(
                    text(badge)
                        .font(TextStyle::new(9.5, 600.0))
                        .color(muted),
                ),
        );
    }
    let mut content = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(6.0)
        .child(main);
    if preset.width > 0 && preset.height > 0 {
        content = content.child(
            text(format!("{} x {}", preset.width, preset.height))
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
    }
    content
}


pub(crate) fn filter_ratio_badge(badge: &filters::RatioBadge, fg: rune::Color, muted: rune::Color) -> El {
    let mut mark = row().items_center().gap(2.0);
    if let Some(prefix) = badge.prefix {
        mark = mark.child(
            text(prefix)
                .font(TextStyle::new(10.5, 600.0))
                .color(muted),
        );
    }
    mark = mark.child(
        row()
            .gap(1.0)
            .px(4.0)
            .h(18.0)
            .items_center()
            .radius(6.0)
            .fill(oklcha(0.5, 0.0, 0.0, 0.12))
            .child(
                text(badge.numerator)
                    .font(TextStyle::new(10.5, 600.0))
                    .color(fg),
            )
            .child(
                text(":")
                    .font(TextStyle::new(10.5, 500.0))
                    .color(muted),
            )
            .child(
                text(badge.denominator)
                    .font(TextStyle::new(10.5, 600.0))
                    .color(fg),
            ),
    );
    if let Some(suffix) = badge.suffix {
        mark = mark.child(
            text(suffix)
                .font(TextStyle::new(10.5, 600.0))
                .color(muted),
        );
    }
    mark
}


pub(crate) fn filter_exclusion_capsule(
    exclusion: &filters::AlbumExclusion,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
) -> El {
    let enabled = exclusion.enabled;
    let key = exclusion.key.clone();
    let label = if exclusion.label.trim().is_empty() {
        exclusion.key.clone()
    } else {
        exclusion.label.clone()
    };
    let label_clone = label.clone();
    let mut capsule = smooth_interactive(
        row()
            .key(format!("filter-exclusion-{}", exclusion.key))
            .role("button")
            .label(if enabled {
                format!("Exclude album {label}: currently excluded, click to skip")
            } else {
                format!("Skip album {label}: currently skipped, click to exclude")
            })
            .focusable(true)
            .hit()
            .h(24.0)
            .px(8.0)
            .center()
            .radius(6.0)
            .fill(if enabled {
                accent
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .hover_fill(if enabled {
                accent.brightness(1.08)
            } else {
                subtle_hover_fill(dark)
            })
            .press_fill(if enabled {
                accent.brightness(0.92)
            } else {
                subtle_press_fill(dark)
            })
            .border(
                1.0,
                if enabled {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.22)
                },
            )
            .hover_group_pointer()
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.toggle_filter_album_exclusion(&key, tx);
            })
            .child(
                text(label_clone)
                    .font(TextStyle::new(10.5, if enabled { 650.0 } else { 550.0 }))
                    .color(if enabled {
                        oklch(0.98, 0.0, 0.0)
                    } else {
                        fg
                    }),
            ),
    );
    if !enabled {
        let remove_key = exclusion.key.clone();
        capsule = capsule.child(
            smooth_interactive(
                row()
                    .key(format!("filter-exclusion-remove-{}", exclusion.key))
                    .role("button")
                    .label(format!("Remove {label} from exclusion history"))
                    .focusable(true)
                    .hit()
                    .pin(None, Some(3.0), Some(1.0), None)
                    .size(18.0, 18.0)
                    .center()
                    .radius(6.0)
                    .backdrop_blur(10.0)
                    .fill(if dark {
                        oklcha(0.8, 0.0, 0.0, 0.20)
                    } else {
                        oklcha(0.1, 0.0, 0.0, 0.14)
                    })
                    .hover_fill(if dark {
                        oklcha(0.8, 0.0, 0.0, 0.32)
                    } else {
                        oklcha(0.1, 0.0, 0.0, 0.24)
                    })
                    .press_fill(if dark {
                        oklcha(0.8, 0.0, 0.0, 0.42)
                    } else {
                        oklcha(0.1, 0.0, 0.0, 0.34)
                    })
                    .border(
                        1.0,
                        if dark {
                            oklcha(0.8, 0.0, 0.0, 0.18)
                        } else {
                            oklcha(0.1, 0.0, 0.0, 0.12)
                        },
                    )
                    .group_opacity(0.0, 1.0)
                    .group_motion(
                        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
                        Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT),
                    )
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.remove_filter_album_exclusion(&remove_key, tx)
                    })
                    .child(
                        rune::icon(&rune_kit::glyphs::CLOSE, 11.0)
                            .color(fg)
                            .a11y_hidden(),
                    ),
            ),
        );
    }
    capsule
}


pub(crate) fn filter_panel(s: &AppState, dark: bool, accent: rune::Color) -> El {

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
    let red = if dark {
        oklch(0.70, 0.19, 25.0)
    } else {
        oklch(0.52, 0.19, 25.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let panel_border = menu_surface_border();
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let control_width = 280.0;
    let mut content = col().w(control_width).gap(10.0);
    let reset_enabled = s.filters.active_count() > 0 || s.show_hidden;
    let reset_button = smooth_interactive(
        row()
            .key("filter-reset")
            .role("button")
            .label("Reset filters")
            .focusable(reset_enabled)
            .disabled(!reset_enabled)
            .hit()
            .h(24.0)
            .px(9.0)
            .center()
            .radius(6.0)
            .fill(if dark {
                oklcha(0.5, 0.0, 0.0, 0.15)
            } else {
                oklcha(0.3, 0.0, 0.0, 0.09)
            })
            .hover_fill(if reset_enabled {
                subtle_hover_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .press_fill(if reset_enabled {
                subtle_press_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                if s.filters.active_count() > 0 || s.show_hidden {
                    s.reset_filters(tx);
                }
            })
            .child(
                text("Reset")
                    .font(TextStyle::new(11.0, 600.0))
                    .color(if reset_enabled { fg } else { muted }),
            ),
    );
    content = content.child(
        row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(
                text("Filters")
                    .font(TextStyle::new(13.0, 650.0))
                    .color(fg),
            )
            .child(reset_button),
    );

    // 1. Media type
    content = content.child(filter_section_label("Type", fg));
    let mut type_row = row().w_full().gap(2.0);
    for (code, label) in filters::MEDIA_TYPES {
        let selected = s.filters.type_selected(code);
        let code_owned = code.to_string();
        type_row = type_row.child(smooth_interactive(
            row()
                .key(format!("filter-type-{code}"))
                .role("checkbox")
                .label(*label)
                .checked(selected)
                .focusable(true)
                .hit()
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .px(1.0)
                .center()
                .radius(8.0)
                .fill(if selected {
                    accent
                } else if dark {
                    oklcha(0.5, 0.0, 0.0, 0.15)
                } else {
                    oklcha(0.3, 0.0, 0.0, 0.09)
                })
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
                .border(
                    1.0,
                    if selected {
                        accent
                    } else {
                        oklcha(0.5, 0.0, 0.0, 0.16)
                    },
                )
                .on_press({
                    let code_owned = code_owned.clone();
                    move |s: &mut AppState, tx: &mut Tx| s.toggle_filter_type(&code_owned, tx)
                })
                .on_secondary_press(move |s: &mut AppState, _press, tx: &mut Tx| {
                    s.context_filter_type(&code_owned, tx)
                })
                .child(
                    text(*label)
                        .font(TextStyle::new(9.5, 600.0))
                        .color(if selected {
                            oklch(0.98, 0.0, 0.0)
                        } else {
                            fg
                        }),
                ),
        ));
    }
    content = content.child(type_row);
    content = content.child(
        row()
            .w_full()
            .h(24.0)
            .items_center()
            .justify_between()
            .child(
                text("Show hidden")
                    .font(TextStyle::new(11.0, 550.0))
                    .color(fg),
            )
            .child(filter_switch(
                "hidden-toggle".to_string(),
                "Show hidden media".to_string(),
                s.show_hidden,
                dark,
                accent,
                |s: &mut AppState, tx: &mut Tx| s.toggle_show_hidden(tx),
            )),
    );

    // Excluded albums
    content = content.child(filter_section_label("Exclude albums", fg));
    let album_input = text_input(&s.filter_album_input, TextStyle::new(11.0, 500.0))
        .key("filter-album-input")
        .label("Exclude album by alias, hash, name or title")
        .single_line()
        .max_len(128)
        .w_full()
        .h(30.0)
        .px(8.0)
        .align_y(Align::Center)
        .radius(8.0)
        .color(fg)
        .caret(accent, accent.brightness(1.4))
        .placeholder("Alias, hash, name or title", muted)
        .fill(transparent)
        .hover_fill(subtle_hover_fill(dark))
        .border(1.0, oklcha(0.5, 0.0, 0.0, 0.20))
        .hover_border(accent)
        .on_edit(|s: &mut AppState| &mut s.filter_album_input)
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            if s.filter_album_error.take().is_some() {
                tx.instant();
            }
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_filter_album_input(tx));
    content = content.child(album_input);
    if let Some(err) = &s.filter_album_error {
        content = content.child(
            text(err.clone())
                .max_w(control_width)
                .wrap()
                .font(TextStyle::new(10.5, 500.0))
                .color(red),
        );
    }
    if !s.nested && s.filters.exclude_param().is_some() {
        content = content.child(
            text("Excluded albums apply when Nested media is enabled.")
                .font(TextStyle::new(9.5, 500.0))
                .color(muted),
        );
    }
    if !s.filters.album_exclusions.is_empty() {
        let mut capsules = row().w_full().gap(4.0).flex_wrap();
        for exclusion in &s.filters.album_exclusions {
            capsules = capsules.child(filter_exclusion_capsule(
                exclusion, dark, accent, fg,
            ));
        }
        content = content.child(capsules);
    }

    // 2. Age ratings
    content = content.child(filter_section_label("Age ratings", fg));
    let mut ratings_col = col().w_full().gap(2.0);
    if s.ratings.is_empty() {
        ratings_col = ratings_col.child(
            row().w_full().justify_center().h(24.0).child(
                text(if s.ratings_loaded {
                    "No age ratings configured"
                } else {
                    "Loading age ratings..."
                })
                .font(TextStyle::new(10.5, 500.0))
                .color(muted),
            ),
        );
    } else {
        for rating in &s.ratings {
            let policy = s
                .filters
                .ratings
                .get(&rating.code)
                .copied()
                .unwrap_or_default();
            let effective = policy.resolve(Some(&rating.preset));
            ratings_col = ratings_col.child(filter_rating_row(
                s,
                dark,
                accent,
                fg,
                muted,
                &rating.code,
                &rating.code,
                policy,
                effective,
            ));
        }
    }
    let unrated_policy = s.filters.unrated_rating;
    ratings_col = ratings_col.child(filter_rating_row(
        s,
        dark,
        accent,
        fg,
        muted,
        "",
        "Unrated",
        unrated_policy,
        unrated_policy.resolve(None),
    ));
    content = content.child(ratings_col);

    // 3. File size
    content = content.child(filter_section_label("File size", fg));
    content = content.child(filter_range_slider(
        s,
        dark,
        accent,
        fg,
        muted,
        "filter-size-slider",
        "Minimum file size",
        "Maximum file size",
        s.filters.size_min_mb,
        s.filters.size_max_mb,
        SIZE_MAX_MB,
        1.0,
        1.0,
        Some((FilterNumberField::SizeMin, FilterNumberField::SizeMax)),
    ));

    // 4. Megapixels
    content = content.child(filter_section_label("Megapixels", fg));
    content = content.child(filter_range_slider(
        s,
        dark,
        accent,
        fg,
        muted,
        "filter-megapixels-slider",
        "Minimum megapixels",
        "Maximum megapixels",
        s.filters.megapixels_min,
        s.filters.megapixels_max,
        MEGAPIXELS_MAX,
        0.01,
        1.2,
        Some((FilterNumberField::MpMin, FilterNumberField::MpMax)),
    ));

    // 5. Resolution
    content = content.child(filter_section_label("Resolution", fg));
    let selected_resolution =
        resolution_preset(&s.filters.resolution_preset).unwrap_or(&RESOLUTION_PRESETS[0]);
    let resolution_trigger_child =
        filter_resolution_option_content(selected_resolution, fg, muted);
    content = content.child(
        filter_choice_trigger(
            s,
            dark,
            fg,
            muted,
            "filter-resolution-select",
            "Resolution preset",
            s.filter_resolution_open,
            resolution_trigger_child,
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.filter_resolution_open = !s.filter_resolution_open;
            if s.filter_resolution_open {
                s.filter_ratio_open = false;
            }
            tx.animated();
        }),
    );
    let fixed_resolution = selected_resolution.width > 0 && selected_resolution.height > 0;
    if fixed_resolution {
        let mut orientation_row = row().w_full().gap(4.0);
        for (value, label) in [("sides", "Any"), ("wide", "Wide"), ("tall", "Tall")] {
            let selected = s.filters.resolution_orientation == value;
            orientation_row = orientation_row.child(smooth_interactive(
                row()
                    .key(format!("filter-resolution-orientation-{value}"))
                    .role("radio")
                    .label(format!("Resolution orientation: {label}"))
                    .checked(selected)
                    .focusable(true)
                    .hit()
                    .grow(1.0)
                    .h(26.0)
                    .center()
                    .radius(7.0)
                    .fill(if selected {
                        accent
                    } else if dark {
                        oklcha(0.5, 0.0, 0.0, 0.14)
                    } else {
                        oklcha(0.3, 0.0, 0.0, 0.08)
                    })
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
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.set_resolution_orientation(value, tx);
                    })
                    .child(
                        text(label)
                            .font(TextStyle::new(10.5, 600.0))
                            .color(if selected {
                                oklch(0.98, 0.0, 0.0)
                            } else {
                                fg
                            }),
                    ),
            ));
        }
        content = content.child(orientation_row);
    }
    if s.filters.resolution_preset == "custom-sides" {
        content = content.child(
            text("Width")
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-width-slider",
            "Minimum width",
            "Maximum width",
            s.filters.width_min,
            s.filters.width_max,
            PIXELS_MAX,
            1.0,
            1.0,
        Some((FilterNumberField::WidthMin, FilterNumberField::WidthMax)),
        ));
        content = content.child(
            text("Height")
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-height-slider",
            "Minimum height",
            "Maximum height",
            s.filters.height_min,
            s.filters.height_max,
            PIXELS_MAX,
            1.0,
            1.0,
        Some((FilterNumberField::HeightMin, FilterNumberField::HeightMax)),
        ));
    } else if s.filters.resolution_preset == "custom-axes" {
        content = content.child(
            text("Long side")
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-longside-slider",
            "Minimum long side",
            "Maximum long side",
            s.filters.resolution_min,
            s.filters.resolution_max,
            PIXELS_MAX,
            1.0,
            1.0,
        Some((FilterNumberField::LongSideMin, FilterNumberField::LongSideMax)),
        ));
        content = content.child(
            text("Short side")
                .font(TextStyle::new(10.0, 500.0))
                .color(muted),
        );
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-shortside-slider",
            "Minimum short side",
            "Maximum short side",
            s.filters.short_side_min,
            s.filters.short_side_max,
            PIXELS_MAX,
            1.0,
            1.0,
        Some((FilterNumberField::ShortSideMin, FilterNumberField::ShortSideMax)),
        ));
    }

    // 6. Ratio
    content = content.child(filter_section_label("Ratio", fg));
    let selected_ratio = ratio_preset(&s.filters.ratio_preset).unwrap_or(&RATIO_PRESETS[0]);
    let mut ratio_trigger_content = row().items_center().gap(6.0).child(
        text(selected_ratio.name)
            .max_w(160.0)
            .truncate()
            .font(TextStyle::new(11.0, 550.0))
            .color(fg),
    );
    if let Some(badge) = selected_ratio.badge.as_ref() {
        ratio_trigger_content = ratio_trigger_content.child(filter_ratio_badge(badge, fg, muted));
    }
    content = content.child(
        filter_choice_trigger(
            s,
            dark,
            fg,
            muted,
            "filter-ratio-select",
            "Ratio preset",
            s.filter_ratio_open,
            ratio_trigger_content,
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.filter_ratio_open = !s.filter_ratio_open;
            if s.filter_ratio_open {
                s.filter_resolution_open = false;
            }
            tx.animated();
        }),
    );
    if s.filters.ratio_preset == "custom" {
        content = content.child(filter_range_slider(
            s,
            dark,
            accent,
            fg,
            muted,
            "filter-ratio-slider",
            "Minimum ratio",
            "Maximum ratio",
            s.filters.ratio_min,
            s.filters.ratio_max,
            RATIO_MAX,
            0.01,
            1.0,
        Some((FilterNumberField::RatioMin, FilterNumberField::RatioMax)),
        ));
    } else if s.filters.ratio_preset == "proportions" {
        content = content.child(filter_proportion_slider(
            s, dark, accent, fg, muted, true,
        ));
        content = content.child(filter_proportion_slider(
            s, dark, accent, fg, muted, false,
        ));
    }

    let max_height = (s.viewport_h.get() - 20.0).max(220.0);
    let mut panel = col()
        .key("filter-panel")
        .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .anchored_fit("filter-button", Side::Bottom, Align::End, 8.0)
        .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .w(300.0)
        .shrink()
        .min_h(0.0)
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
        .child(
            col()
                .key("filter-panel-scroll")
                .w_full()
                .max_h(max_height)
                .shrink()
                .min_h(0.0)
                .padding(10.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        );

    if s.filter_resolution_open {
        let mut options = col()
            .key("filter-resolution-dropdown")
            .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
            .w(280.0)
            .gap(1.0)
            .padding(4.0)
            .radius(10.0)
            .backdrop_blur(18.0)
            .fill(menu_surface_bg(dark))
            .border(1.0, panel_border)
            .shadow(10.0, 24.0, oklcha(0.0, 0.0, 0.0, 0.30));
        let mut list = col().w_full().gap(1.0);
        for preset in RESOLUTION_PRESETS {
            let selected = s
                .filters
                .resolution_preset
                .eq_ignore_ascii_case(preset.value);
            let value = preset.value.to_string();
            list = list.child(smooth_interactive(
                row()
                    .key(format!("filter-resolution-option-{}", preset.value))
                    .role("option")
                    .label(format!("Resolution: {}", preset.name))
                    .checked(selected)
                    .focusable(true)
                    .hit()
                    .h(30.0)
                    .w_full()
                    .px(7.0)
                    .items_center()
                    .radius(6.0)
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
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.set_resolution_preset(&value, tx);
                    })
                    .child(filter_resolution_option_content(
                        preset,
                        if selected { oklch(0.98, 0.0, 0.0) } else { fg },
                        if selected {
                            oklcha(1.0, 0.0, 0.0, 0.80)
                        } else {
                            muted
                        },
                    )),
            ));
        }
        options = options.child(
            col()
                .key("filter-resolution-options-scroll")
                .w_full()
                .max_h(320.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        );
        if fixed_resolution {
            options = options.child(filter_divider());
            options = options.child(
                row()
                    .w_full()
                    .h(30.0)
                    .px(6.0)
                    .items_center()
                    .justify_between()
                    .child(
                        text("Strict match")
                            .font(TextStyle::new(11.0, 550.0))
                            .color(fg),
                    )
                    .child(filter_switch(
                        "filter-resolution-strict".to_string(),
                        "Strict match".to_string(),
                        s.filters.resolution_strict,
                        dark,
                        accent,
                        |s: &mut AppState, tx: &mut Tx| {
                            let strict = !s.filters.resolution_strict;
                            s.set_resolution_strict(strict, tx);
                        },
                    )),
            );
        }
        panel = panel.child(options.anchored_fit(
            "filter-resolution-select",
            Side::Bottom,
            Align::Start,
            4.0,
        ));
    }

    if s.filter_ratio_open {
        let mut list = col()
            .key("filter-ratio-dropdown")
            .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
            .on_background_press(|_s: &mut AppState, _tx: &mut Tx| {})
            .w(280.0)
            .gap(1.0)
            .padding(4.0)
            .radius(10.0)
            .backdrop_blur(18.0)
            .fill(menu_surface_bg(dark))
            .border(1.0, panel_border)
            .shadow(10.0, 24.0, oklcha(0.0, 0.0, 0.0, 0.30));
        let mut rows = col().w_full().gap(1.0);
        for preset in RATIO_PRESETS {
            let selected = s.filters.ratio_preset == preset.value;
            let value = preset.value.to_string();
            let mut label_row = row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(
                    text(preset.name)
                        .max_w(160.0)
                        .truncate()
                        .font(TextStyle::new(11.0, 550.0))
                        .color(if selected {
                            oklch(0.98, 0.0, 0.0)
                        } else {
                            fg
                        }),
                );
            if let Some(badge) = preset.badge.as_ref() {
                label_row = label_row.child(filter_ratio_badge(
                    badge,
                    if selected { oklch(0.98, 0.0, 0.0) } else { fg },
                    if selected {
                        oklcha(1.0, 0.0, 0.0, 0.80)
                    } else {
                        muted
                    },
                ));
            }
            rows = rows.child(smooth_interactive(
                row()
                    .key(format!("filter-ratio-option-{}", preset.value))
                    .role("option")
                    .label(format!("Ratio: {}", preset.name))
                    .checked(selected)
                    .focusable(true)
                    .hit()
                    .h(30.0)
                    .w_full()
                    .px(7.0)
                    .items_center()
                    .radius(6.0)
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
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.set_ratio_preset(&value, tx);
                    })
                    .child(label_row),
            ));
        }
        list = list.child(
            col()
                .key("filter-ratio-options-scroll")
                .w_full()
                .max_h(360.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(rows),
        );
        panel = panel.child(list.anchored_fit(
            "filter-ratio-select",
            Side::Bottom,
            Align::Start,
            4.0,
        ));
    }
    panel
}
