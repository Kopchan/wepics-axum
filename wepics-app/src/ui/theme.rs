use crate::*;

pub(crate) fn snap_proportion(value: f32) -> f32 {
    ((value.clamp(PROPORTION_MIN, PROPORTION_MAX)) * 2.0).round() / 2.0
}


pub(crate) fn collapse_proportion(low: &mut f32, high: &mut Option<f32>) {
    let current_high = high.unwrap_or(*low).max(*low);
    let single = if (current_high - *low).abs() < f32::EPSILON {
        *low
    } else {
        snap_proportion((*low + current_high) * 0.5)
    };
    *low = single;
    *high = Some(single);
}

pub(crate) fn smooth_interactive(el: El) -> El {
    let curve = || Curve::tween(UI_MOTION_SECS, Easing::EASE_OUT);
    el.hover_motion(curve(), curve())
        .press_motion(curve(), curve())
}


pub(crate) fn menu_surface_bg(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.10, 0.004, 265.0, 0.78)
    } else {
        oklcha(0.98, 0.002, 265.0, 0.84)
    }
}


pub(crate) fn menu_surface_border() -> rune::Color {
    oklcha(0.5, 0.0, 0.0, 0.16)
}


pub(crate) fn menu_transition(el: El) -> El {
    el.transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
}


pub(crate) fn subtle_hover_fill(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.8, 0.0, 0.0, 0.10)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.08)
    }
}


pub(crate) fn subtle_press_fill(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.8, 0.0, 0.0, 0.18)
    } else {
        oklcha(0.1, 0.0, 0.0, 0.15)
    }
}


pub(crate) fn control_hover_fill(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.82, 0.0, 0.0, 0.18)
    } else {
        oklcha(0.12, 0.0, 0.0, 0.14)
    }
}


pub(crate) fn control_press_fill(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.78, 0.0, 0.0, 0.26)
    } else {
        oklcha(0.12, 0.0, 0.0, 0.22)
    }
}


pub(crate) fn control_hover_border(dark: bool) -> rune::Color {
    if dark {
        oklcha(0.8, 0.0, 0.0, 0.30)
    } else {
        oklcha(0.2, 0.0, 0.0, 0.26)
    }
}
