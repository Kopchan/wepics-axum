use crate::*;

pub(crate) fn thumbnail_corners_light(img: &Image) -> Option<ThumbCorners> {
    let mips = img.mip_count();
    if mips == 0 {
        return None;
    }
    let mut level = mips.saturating_sub(1);
    for candidate in (0..mips).rev() {
        if let Some((width, height)) = img.with_mip(candidate, |w, h, _| (w, h))
            && width >= 8
            && height >= 8
        {
            level = candidate;
            break;
        }
    }
    img.with_mip(level, |width, height, bytes| {
        let mut sums = [0.0_f32; 4];
        let mut counts = [0.0_f32; 4];
        let half_w = width / 2;
        let half_h = height / 2;
        for y in 0..height {
            for x in 0..width {
                let index = ((y * width + x) * 4) as usize;
                let Some(pixel) = bytes.get(index..index + 4) else {
                    continue;
                };
                let red = pixel[0] as f32;
                let green = pixel[1] as f32;
                let blue = pixel[2] as f32;
                let luma = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
                let quadrant = (usize::from(y >= half_h) << 1) | usize::from(x >= half_w);
                sums[quadrant] += luma;
                counts[quadrant] += 1.0;
            }
        }
        let light = |index: usize| {
            if counts[index] <= 0.0 {
                false
            } else {
                sums[index] / counts[index] / 255.0 > 0.56
            }
        };
        ThumbCorners {
            top_left: light(0),
            top_right: light(1),
            bottom_left: light(2),
            bottom_right: light(3),
        }
    })
}


pub(crate) fn format_media_bytes(bytes: i64) -> String {
    let bytes = bytes.max(0) as f64;
    if bytes < 1024.0 {
        return format!("{:.0} B", bytes);
    }
    let kib = bytes / 1024.0;
    if kib < 1024.0 {
        return format!("{kib:.0} KiB");
    }
    let mib = kib / 1024.0;
    if mib < 1024.0 {
        return format!("{mib:.1} MiB");
    }
    format!("{:.2} GiB", mib / 1024.0)
}


pub(crate) fn format_media_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.1 {
        return "< .1s".to_string();
    }
    if seconds < 1.0 {
        let tenths = (seconds * 10.0).round() as u64;
        if tenths >= 10 {
            return "1s".to_string();
        }
        return format!(".{tenths}s");
    }
    let total = seconds.round() as u64;
    if total < 60 {
        format!("{total}s")
    } else if total < 3600 {
        format!("{}m{:02}s", total / 60, total % 60)
    } else {
        format!("{}h{:02}m", total / 3600, (total % 3600) / 60)
    }
}


pub(crate) fn format_overlay_bitrate(bits_per_second: f64) -> String {
    let bps = bits_per_second.max(0.0);
    if bps < 1_000.0 {
        return format!("{bps:.0} bps");
    }
    if bps < 1_000_000.0 {
        let kbps = bps / 1_000.0;
        return if kbps < 10.0 {
            format!("{kbps:.1} Kbps")
        } else {
            format!("{kbps:.0} Kbps")
        };
    }
    if bps < 1_000_000_000.0 {
        let mbps = bps / 1_000_000.0;
        return if mbps < 10.0 {
            format!("{mbps:.2} Mbps")
        } else {
            format!("{mbps:.1} Mbps")
        };
    }
    format!("{:.2} Gbps", bps / 1_000_000_000.0)
}


pub(crate) fn format_codec(codec: &str) -> String {
    let lower = codec.trim().to_ascii_lowercase();
    match lower.as_str() {
        "h264" | "avc" | "avc1" => "H.264".to_string(),
        "h265" | "hevc" | "hev1" | "hvc1" => "H.265".to_string(),
        "av1" | "av01" => "AV1".to_string(),
        "vp9" | "vp09" => "VP9".to_string(),
        "vp8" => "VP8".to_string(),
        "mpeg4" | "mp4v" => "MPEG-4".to_string(),
        "mpeg2" | "mp2v" => "MPEG-2".to_string(),
        "prores" => "ProRes".to_string(),
        _ => codec.trim().to_ascii_uppercase(),
    }
}


pub(crate) fn format_overlay_fps(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.01 {
        format!("{:.0}", fps)
    } else {
        let mut text = format!("{fps:.2}");
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    }
}


pub(crate) fn format_exact_datetime(raw: &str) -> String {
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(raw.trim()) {
        return parsed
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
    }
    raw.to_string()
}


pub(crate) fn overlay_meta_width(parts: &[String], size: f32, gap: f32) -> f32 {
    if parts.is_empty() {
        return 0.0;
    }
    let text_width: f32 = parts.iter().map(|part| approx_text_width(part, size)).sum();
    text_width + gap * (parts.len().saturating_sub(1)) as f32
}


pub(crate) fn overlay_measured_width(value: &str, size: f32, weight: f32) -> f32 {
    rune::text::measure(value, &[], TextStyle::new(size, weight), None).0
}


pub(crate) fn overlay_meta_measured_width(parts: &[String], size: f32, weight: f32, gap: f32) -> f32 {
    if parts.is_empty() {
        return 0.0;
    }
    let text_width: f32 = parts
        .iter()
        .map(|part| overlay_measured_width(part, size, weight))
        .sum();
    text_width + gap * (parts.len().saturating_sub(1)) as f32
}


pub(crate) fn overlay_meta_lines(parts: &[String], size: f32, weight: f32, gap: f32, max_w: f32) -> usize {
    if parts.is_empty() {
        return 0;
    }
    let max_w = max_w.max(1.0);
    let mut lines = 1usize;
    let mut line_w = 0.0_f32;
    for part in parts {
        let part_w = overlay_measured_width(part, size, weight);
        if line_w > 0.0 && line_w + gap + part_w > max_w {
            lines += 1;
            line_w = part_w;
        } else {
            line_w += if line_w > 0.0 { gap + part_w } else { part_w };
        }
    }
    lines
}


pub(crate) fn overlay_meta_min_width(
    parts: &[String],
    size: f32,
    weight: f32,
    gap: f32,
    max_lines: usize,
) -> f32 {
    if parts.is_empty() {
        return 0.0;
    }
    let mut lo = parts
        .iter()
        .map(|part| overlay_measured_width(part, size, weight))
        .fold(0.0_f32, f32::max)
        .max(1.0);
    let mut hi = overlay_meta_measured_width(parts, size, weight, gap).max(lo);
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        if overlay_meta_lines(parts, size, weight, gap, mid) <= max_lines {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}


pub(crate) fn build_tags_line(tags: &[String], max_w: f32, font_size: f32) -> Option<String> {
    let parts: Vec<String> = tags
        .iter()
        .filter_map(|tag| {
            let name = tag.trim().trim_start_matches('#');
            (!name.is_empty()).then(|| format!("#{name}"))
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    let space_w = approx_text_width(" ", font_size);
    let gap = space_w.max(4.0);
    let full_width = overlay_meta_width(&parts, font_size, gap);
    if full_width <= max_w {
        return Some(parts.join(" "));
    }
    let ellipsis = "...";
    let reserve =
        approx_text_width(" ...", font_size).max(approx_text_width(ellipsis, font_size) + gap);
    let budget = (max_w - reserve).max(0.0);
    let mut visible = Vec::new();
    let mut width = 0.0_f32;
    for part in &parts {
        let part_w = approx_text_width(part, font_size);
        let add = if visible.is_empty() {
            part_w
        } else {
            gap + part_w
        };
        if width + add <= budget {
            width += add;
            visible.push(part.clone());
        } else {
            break;
        }
    }
    if visible.is_empty() {
        Some(ellipsis.to_string())
    } else {
        Some(format!("{} ...", visible.join(" ")))
    }
}


pub(crate) fn overlay_negative(light: bool) -> (rune::Color, rune::Color) {
    if light {
        (oklch(0.0, 0.0, 0.0), oklcha(1.0, 0.0, 0.0, 0.62))
    } else {
        (oklch(1.0, 0.0, 0.0), oklcha(0.0, 0.0, 0.0, 0.60))
    }
}


pub(crate) fn rating_code(level: i64) -> &'static str {
    match level {
        10 => "G",
        20 => "PG12",
        30 => "R15",
        40 => "R18",
        50 => "R18G",
        _ => "RATED",
    }
}


pub(crate) fn hard_overlay_text(
    value: impl Into<String>,
    size: f32,
    weight: f32,
    fill: rune::Color,
    shadow: rune::Color,
) -> El {
    let value = value.into();
    text(value)
        .font(TextStyle::new(size, weight))
        .color(fill)
        .text_shadow(0.0, 1.0, 3.0, shadow)
        .text_shadow(0.0, 0.0, 9.0, shadow)
}


pub(crate) fn hard_negative_overlay(
    s: &AppState,
    item: &MediaItem,
    idx: usize,
    item_key: &str,
    thumb_key: &str,
    w: f32,
    h: f32,
) -> El {
    let tone = s.thumb_tone.get(thumb_key).copied().unwrap_or_default();
    let (title_fill, title_shadow) = overlay_negative(tone.top_left);
    let (meta_right_fill, meta_right_shadow) = overlay_negative(tone.top_right);
    let (meta_left_fill, meta_left_shadow) = overlay_negative(tone.top_left);
    let (tags_fill, tags_shadow) = overlay_negative(tone.bottom_left);
    let (button_fill, button_shadow) = overlay_negative(tone.bottom_right);

    let ext = item.ext.trim().trim_start_matches('.').to_ascii_uppercase();
    let codec = item
        .codec
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(format_codec);
    let container = match (ext.is_empty(), codec) {
        (true, Some(codec)) => codec,
        (false, Some(codec)) => format!("{ext}/{codec}"),
        (false, None) => ext,
        (true, None) => String::new(),
    };
    let mut meta_parts = Vec::new();
    if !container.is_empty() {
        meta_parts.push(container);
    }
    let mut date_index = None;
    let mut exact_date = None;
    if let Some(date) = item.date.as_deref() {
        let date = date.trim();
        if let Some(day) = date.get(..10) {
            date_index = Some(meta_parts.len());
            meta_parts.push(day.to_string());
            exact_date = Some(format_exact_datetime(date));
        }
    }
    if item.width > 0 && item.height > 0 {
        let fps = item.framerate.filter(|fps| fps.is_finite() && *fps > 0.0);
        let resolution = if fps.is_some() {
            format!("{}x{}", item.width, item.height)
        } else {
            format!("{}×{}", item.width, item.height)
        };
        let resolution = match fps {
            Some(fps) => format!("{resolution}/{}fps", format_overlay_fps(fps)),
            None => resolution,
        };
        meta_parts.push(resolution);
    }
    if item.size > 0 {
        meta_parts.push(format_media_bytes(item.size));
    }
    if let Some(bitrate) = item
        .bitrate
        .filter(|value| value.is_finite() && *value > 0.0)
    {
        meta_parts.push(format_overlay_bitrate(bitrate));
    }
    if let Some(duration) = item
        .duration
        .filter(|value| value.is_finite() && *value > 0.0)
    {
        meta_parts.push(format_media_duration(duration));
    }

    let title_size = if w >= 220.0 {
        14.5
    } else if w >= 160.0 {
        13.0
    } else {
        11.5
    };
    let meta_size = if w >= 180.0 { 9.8 } else { 9.0 };
    let meta_gap = 6.0_f32;
    let title = item
        .name
        .trim()
        .is_empty()
        .then(|| item.file_name().unwrap_or_else(|| item.hash.clone()))
        .unwrap_or_else(|| item.name.trim().to_string());
    let mut badge_parts = Vec::new();
    if item.hidden {
        badge_parts.push("HIDDEN".to_string());
    }
    if let Some(level) = s.effective_rating_level(item) {
        let code = s
            .ratings
            .iter()
            .find(|rating| rating.level == level)
            .map(|rating| rating.code.clone())
            .unwrap_or_else(|| rating_code(level).to_string());
        badge_parts.push(code);
    }

    let avail = (w - 20.0).max(24.0);
    let meta_weight = 430.0;
    let title_natural = overlay_measured_width(&title, title_size, 600.0);
    let mut title_width = title_natural.min(avail);
    let mut meta_width = avail;
    let mut meta_top_right = true;
    if !meta_parts.is_empty() {
        let meta_single =
            overlay_meta_measured_width(&meta_parts, meta_size, meta_weight, meta_gap);
        let half_title = (avail * 0.5).min(title_natural);
        let half_available = (avail - half_title - meta_gap).max(40.0);
        let half_lines = overlay_meta_lines(
            &meta_parts,
            meta_size,
            meta_weight,
            meta_gap,
            half_available,
        );
        if half_lines > 2 && h >= 86.0 && title_natural > avail * 0.5 {
            meta_top_right = false;
            title_width = title_natural.min(avail);
            meta_width = avail;
        } else if title_natural + meta_gap + meta_single <= avail {
            title_width = title_natural;
            meta_width = meta_single.max(1.0);
        } else {
            let min_meta_width = overlay_meta_min_width(
                &meta_parts,
                meta_size,
                meta_weight,
                meta_gap,
                2,
            );
            let max_title_width = (avail - meta_gap - min_meta_width).max(0.0);
            title_width = title_natural.min(max_title_width);
            meta_width = (avail - title_width - meta_gap).max(40.0).min(avail);
        }
    }

    let date_hovered = s.hovered_media_date.as_deref() == Some(item_key);
    let make_meta_row =
        |align_end: bool, fill: rune::Color, shadow: rune::Color, row_width: f32| -> El {
            let mut meta_row = row().w(row_width).flex_wrap().gap(meta_gap);
            meta_row = if align_end {
                meta_row.justify_end()
            } else {
                meta_row.justify_start()
            };
            for (index, part) in meta_parts.iter().enumerate() {
                if Some(index) == date_index {
                    let hover_key = item_key.to_string();
                    let date_el = hard_overlay_text(part.clone(), meta_size, 430.0, fill, shadow)
                        .hit()
                        .on_hover_change(move |s: &mut AppState, inside: bool, tx: &mut Tx| {
                            if inside {
                                if s.hovered_media_date.as_deref() != Some(hover_key.as_str()) {
                                    s.hovered_media_date = Some(hover_key.clone());
                                    tx.instant();
                                }
                            } else if s.hovered_media_date.as_deref() == Some(hover_key.as_str()) {
                                s.hovered_media_date = None;
                                tx.instant();
                            }
                        });
                    meta_row = meta_row.child(date_el);
                } else {
                    meta_row = meta_row.child(hard_overlay_text(
                        part.clone(),
                        meta_size,
                        430.0,
                        fill,
                        shadow,
                    ));
                }
            }
            meta_row
        };

    let meta_fill = if meta_top_right {
        meta_right_fill
    } else {
        meta_left_fill
    };
    let meta_shadow = if meta_top_right {
        meta_right_shadow
    } else {
        meta_left_shadow
    };
    let meta_block = if meta_parts.is_empty() {
        None
    } else {
        let mut block = col()
            .w(meta_width)
            .items_end()
            .gap(1.0)
            .child(make_meta_row(
                meta_top_right,
                meta_fill,
                meta_shadow,
                meta_width,
            ));
        if date_hovered && let Some(exact) = exact_date.as_deref() {
            block = block.child(
                hard_overlay_text(exact, meta_size, 430.0, meta_fill, meta_shadow)
                    .max_w(meta_width)
                    .wrap(),
            );
        }
        if meta_top_right {
            Some(block.pin(None, Some(9.0), Some(10.0), None))
        } else {
            Some(block)
        }
    };

    let title_el = text(title)
        .max_w(title_width)
        .truncate()
        .font(TextStyle::new(title_size, 600.0))
        .color(title_fill)
        .text_shadow(0.0, 1.0, 4.0, title_shadow)
        .text_shadow(0.0, 0.0, 10.0, title_shadow);
    let header_width = if meta_top_right && !meta_parts.is_empty() {
        (avail - meta_width - meta_gap).max(title_width)
    } else {
        avail
    };
    let album_link = item.album.as_ref().map(|album| {
        let album_key = album
            .alias
            .as_deref()
            .map(str::trim)
            .filter(|alias| !alias.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| album.hash.clone());
        let album_name = album.name.trim();
        let album_name = if album_name.is_empty() {
            album_key.clone()
        } else {
            album_name.to_string()
        };
        let nav_key = album_key.clone();
        let tab_key = album_key.clone();
        let window_key = album_key.clone();
        let link = smooth_interactive(
            row()
                .key(format!("media-album-link-{item_key}"))
                .hit()
                .role("button")
                .label(format!("Open album {album_name}"))
                .focusable(true)
                .h(14.0)
                .w_fit()
                .self_start()
                .max_w((header_width - 4.0).max(8.0))
                .px(2.0)
                .items_center()
                .radius(4.0)
                .fill(oklcha(0.5, 0.0, 0.0, 0.0))
                .hover_fill(oklcha(0.5, 0.0, 0.0, 0.20))
                .press_fill(oklcha(0.5, 0.0, 0.0, 0.30))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.switch_album(&nav_key, tx);
                })
                .on_middle_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.open_album_new_tab(&tab_key, tx);
                })
                .on_press_with(rune::Mods::SHIFT, move |s: &mut AppState, tx: &mut Tx| {
                    s.open_album_new_window(&window_key, tx);
                }),
        );
        link.child(
            text(album_name)
                .max_w((header_width - 8.0).max(8.0))
                .truncate()
                .font(TextStyle::new(9.0, 500.0))
                .color(title_fill)
                .text_shadow(0.0, 1.0, 3.0, title_shadow)
                .text_shadow(0.0, 0.0, 8.0, title_shadow),
        )
    });
    let header = if meta_top_right {
        let mut header = col()
            .absolute(10.0, 9.0)
            .w(header_width)
            .gap(1.0)
            .child(title_el);
        if let Some(album_link) = album_link {
            header = header.child(album_link);
        }
        header
    } else {
        let mut header = col().absolute(10.0, 9.0).w(avail).gap(2.0).child(title_el);
        if let Some(album_link) = album_link {
            header = header.child(album_link);
        }
        if let Some(meta_block) = meta_block.clone() {
            header = header.child(meta_block);
        }
        header
    };

    let card_key = item_key.to_string();
    let more_button = row()
        .key(format!("media-more-{item_key}"))
        .absolute((w - 30.0).max(4.0), (h - 30.0).max(4.0))
        .size(24.0, 24.0)
        .center()
        .radius(12.0)
        .fill(oklcha(0.0, 0.0, 0.0, 0.0))
        .hit()
        .role("button")
        .label("Media actions")
        .focusable(true)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .hover_scale(1.12)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.open_media_menu(idx, MenuAnchor::Card(card_key.clone()), tx);
        })
        .child(hard_overlay_text(
            "···",
            16.0,
            700.0,
            button_fill,
            button_shadow,
        ));

    let mut overlay = el()
        .key(format!("media-overlay-{item_key}"))
        .absolute(0.0, 0.0)
        .size(w, h)
        .group_opacity(0.0, 1.0)
        .group_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.16, Easing::EASE_OUT),
        )
        .child(header);
    if meta_top_right && let Some(meta_block) = meta_block {
        overlay = overlay.child(meta_block);
    }
    overlay = overlay.child(more_button);

    let tags_width = (w - 20.0 - 34.0).max(24.0);
    let tags_line = build_tags_line(&item.tags, tags_width, 9.8);
    let has_tags = tags_line.is_some();
    if let Some(tags_line) = tags_line {
        overlay = overlay.child(
            hard_overlay_text(tags_line, 9.8, 420.0, tags_fill, tags_shadow)
                .absolute(10.0, (h - 24.0).max(8.0))
                .max_w(tags_width)
                .truncate(),
        );
    }
    if !badge_parts.is_empty() && h >= 76.0 {
        let badge_y = if has_tags {
            (h - 24.0 - 14.0).max(8.0)
        } else {
            (h - 24.0).max(8.0)
        };
        overlay = overlay.child(
            hard_overlay_text(badge_parts.join(" · "), 9.2, 480.0, tags_fill, tags_shadow)
                .absolute(10.0, badge_y)
                .max_w((w - 48.0).max(20.0)),
        );
    }
    overlay
}


pub(crate) fn build_card(s: &AppState, idx: usize, x: f32, y: f32, w: f32, h: f32, key: &str) -> El {
    let item = match s.items.get(idx) {
        Some(item) => item,
        None => return el().absolute(x, y).size(w, h),
    };
    let item_key = item.key(&s.album);
    let card_key = item_key.clone();
    let blur_policy = s.effective_rating_policy(item) == RatingPolicy::Blur;
    let revealed = s.blur_revealed.as_deref() == Some(item_key.as_str());
    let mut card = el()
        .key(key)
        .absolute(x, y)
        .size(w, h)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(oklch(0.24, 0.01, (idx as f32 * 37.0) % 360.0))
        .click_slop(24.0)
        .hover_group_pointer()
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.open_media(idx, tx))
        .on_secondary_press(move |s: &mut AppState, press, tx: &mut Tx| {
            s.open_media_menu(idx, MenuAnchor::Point(press.x, press.y), tx);
        });
    if blur_policy {
        let press_key = item_key.clone();
        card = card.on_pressing_change(move |s: &mut AppState, pressing, tx: &mut Tx| {
            let next = if pressing {
                Some(press_key.clone())
            } else if s.blur_revealed.as_deref() == Some(press_key.as_str()) {
                None
            } else {
                s.blur_revealed.clone()
            };
            if s.blur_revealed != next {
                s.blur_revealed = next;
                tx.instant();
            }
        });
    }
    let spec = s.thumb_spec_for(w, h);
    let thumb_key = format!("{item_key}@{spec}");
    let mut media = el()
        .absolute(0.0, 0.0)
        .size(w, h)
        .radius(10.0)
        .clip_rounded(10.0);
    if let Some(img) = s.images.get(&thumb_key)
        && img.is_ready()
    {
        media = media.pixels_fit(img.pixels(), SurfaceFit::Fit);
    }
    if let Some(player) = s.videos.get(&item_key) {
        media = media.child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .radius(10.0)
                .clip_rounded(10.0)
                .video(player, SurfaceFit::Fit),
        );
    }
    if blur_policy {
        let sigma = if revealed { 0.0 } else { 20.0 };
        media = media
            .blur(sigma)
            .blur_motion(Curve::tween(0.16, Easing::EASE_OUT));
    }
    card = card.child(media);
    card = card.child(hard_negative_overlay(
        s, item, idx, &card_key, &thumb_key, w, h,
    ));
    if let Some(overlay) = debug_overlay(s, item, &item_key, &thumb_key, &spec, w, h) {
        card = card.child(overlay);
    }
    card
}


pub(crate) fn debug_overlay(
    s: &AppState,
    item: &MediaItem,
    video_key: &str,
    thumb_key: &str,
    spec: &str,
    w: f32,
    h: f32,
) -> Option<El> {
    if !s.show_debug {
        return None;
    }
    let stat = s.thumb_stats.get(thumb_key);
    let srv = stat
        .and_then(|st| st.server_ms)
        .map(|ms| format!("{ms}ms"))
        .unwrap_or_else(|| "…".to_string());
    let dec = match stat {
        Some(st) => {
            if let Some(ms) = st.decode_ms {
                format!("{ms}ms")
            } else if let Some(err) = &st.error {
                format!("err: {err}")
            } else {
                "…".to_string()
            }
        }
        None => "…".to_string(),
    };
    let mut lines = Vec::new();
    if item.media_type == "video" {
        let status = if let Some(player) = s.videos.get(video_key) {
            let dur = player
                .duration()
                .map(|d| format!("{d:.1}s"))
                .unwrap_or_else(|| "?".to_string());
            format!(
                "video {:?} · buf={} · t={:.1}/{dur}",
                player.state(),
                player.is_buffering(),
                player.time()
            )
        } else if s.video_failed.contains(video_key) {
            "video failed → poster".to_string()
        } else if s.video_queue.is_pending(&format!("{video_key}@{spec}")) {
            "video transcoding".to_string()
        } else {
            "video queued".to_string()
        };
        lines.push(status);
    }
    let mut line2 = format!("srv {srv} · dec {dec}");
    if let Some(bytes) = stat.and_then(|st| st.bytes) {
        line2.push_str(&format!(" · {} KiB", bytes / 1024));
    }
    if let Some(via) = stat.and_then(|st| st.via) {
        line2.push_str(&format!(" · {via}"));
    }
    lines.push(line2);
    lines.push(format!(
        "{:.0}×{:.0} · req {spec} · src {}×{}",
        w, h, item.width, item.height
    ));
    let mut overlay = col()
        .absolute(6.0, 6.0)
        .max_w((w - 12.0).max(40.0))
        .px(5.0)
        .py(3.0)
        .radius(5.0)
        .gap(1.0)
        .fill(oklcha(0.04, 0.0, 0.0, 0.68));
    for line in lines {
        overlay = overlay.child(
            text(line)
                .font(TextStyle::new(10.0, 500.0))
                .color(oklch(0.97, 0.0, 0.0)),
        );
    }
    Some(overlay.group_opacity(0.0, 1.0).group_motion(
        Curve::tween(0.15, Easing::EASE_OUT),
        Curve::tween(0.15, Easing::EASE_OUT),
    ))
}


pub(crate) fn build_justified_row(s: &AppState, row_idx: usize) -> El {
    let Some(row) = s.layout.rows.get(row_idx) else {
        return el().w_full().h(TARGET_ROW_H);
    };
    let cards: Vec<El> = row
        .items
        .iter()
        .map(|p| {
            let key = s
                .items
                .get(p.idx)
                .map(|item| item.key(&s.album))
                .unwrap_or_else(|| format!("missing-{}", p.idx));
            build_card(s, p.idx, p.x, p.y, p.w, p.h, &key)
        })
        .collect();
    el().w_full().h(row.total_h).children(cards)
}


pub(crate) fn build_justified_col(s: &AppState, col_idx: usize) -> El {
    let Some(col) = s.layout.rows.get(col_idx) else {
        return el().w(s.target_size + GAP).h(s.layout.total_h.max(1.0));
    };
    let cards: Vec<El> = col
        .items
        .iter()
        .map(|p| {
            let key = s
                .items
                .get(p.idx)
                .map(|item| item.key(&s.album))
                .unwrap_or_else(|| format!("missing-{}", p.idx));
            build_card(s, p.idx, p.x, p.y, p.w, p.h, &key)
        })
        .collect();
    el().w(col.total_h)
        .h(s.layout.total_h.max(1.0))
        .children(cards)
}


pub(crate) fn build_masonry_strip(s: &AppState, strip_idx: usize) -> El {
    let Some(strip) = s.layout.strips.get(strip_idx) else {
        return el().w_full().h(MASONRY_STRIP_H);
    };
    let cards: Vec<El> = s.layout.cards[strip.start..strip.end]
        .iter()
        .map(|c| {
            let key = s
                .items
                .get(c.idx)
                .map(|item| item.key(&s.album))
                .unwrap_or_else(|| format!("missing-{}", c.idx));
            build_card(s, c.idx, c.x, c.y - strip.y, c.w, c.h, &key)
        })
        .collect();
    el().w_full().h(strip.h).children(cards)
}


pub(crate) fn build_horizontal_band(s: &AppState, band_idx: usize) -> El {
    let Some(strip) = s.layout.strips.get(band_idx) else {
        return el().w(MASONRY_BAND_W).h(1.0);
    };
    let base_x = strip.y;
    let cards: Vec<El> = s.layout.cards[strip.start..strip.end]
        .iter()
        .map(|c| {
            let key = s
                .items
                .get(c.idx)
                .map(|item| item.key(&s.album))
                .unwrap_or_else(|| format!("missing-{}", c.idx));
            build_card(s, c.idx, c.x - base_x, c.y, c.w, c.h, &key)
        })
        .collect();
    el().w(strip.h)
        .h(s.layout.masonry_h.max(1.0))
        .children(cards)
}
