use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayoutMode {
    Justified,
    Masonry,
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResizeAnchor {
    Start,
    End,
    Center(usize),
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orientation {
    Vertical,
    Horizontal,
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FitMode {
    FillWindow,
    StrictSize,
}


#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedItem {
    pub(crate) idx: usize,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}


#[derive(Clone, Debug)]
pub(crate) struct JustRow {
    pub(crate) y: f32,
    pub(crate) h: f32,
    pub(crate) total_h: f32,
    pub(crate) items: Vec<PlacedItem>,
}


#[derive(Clone, Copy, Debug)]
pub(crate) struct MasonryCard {
    pub(crate) idx: usize,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}


#[derive(Clone, Copy, Debug)]
pub(crate) struct MasonryStrip {
    pub(crate) y: f32,
    pub(crate) h: f32,
    pub(crate) start: usize,
    pub(crate) end: usize,
}


#[derive(Clone, Debug)]
pub(crate) struct Layout {
    pub(crate) width_bucket: u32,
    pub(crate) version: u64,
    pub(crate) rows: Vec<JustRow>,
    pub(crate) total_h: f32,
    pub(crate) cards: Vec<MasonryCard>,
    pub(crate) strips: Vec<MasonryStrip>,
    pub(crate) masonry_h: f32,
    pub(crate) masonry_w: f32,
    pub(crate) just_w: f32,
}


impl Layout {
    pub(crate) fn empty() -> Self {
        Self {
            width_bucket: 0,
            version: 0,
            rows: Vec::new(),
            total_h: 0.0,
            cards: Vec::new(),
            strips: Vec::new(),
            masonry_h: 0.0,
            masonry_w: 0.0,
            just_w: 0.0,
        }
    }
}


pub(crate) fn compute_justified(
    items: &[MediaItem],
    avail_w: f32,
    avail_h: f32,
    target_size: f32,
    orientation: Orientation,
    fit: FitMode,
) -> (Vec<JustRow>, f32, f32) {
    let mut rows = Vec::new();
    if items.is_empty() {
        return (rows, 0.0, 0.0);
    }
    let mut i = 0usize;
    let mut pos = 0.0f32;
    match (orientation, fit) {
        (Orientation::Vertical, FitMode::FillWindow) => {
            while i < items.len() {
                let start = i;
                let mut sum_aspect = 0.0f32;
                let mut n = 0usize;
                while i < items.len() {
                    let a = items[i].aspect();
                    let candidate_n = n + 1;
                    let natural_w = (sum_aspect + a) * target_size + GAP * (candidate_n - 1) as f32;
                    sum_aspect += a;
                    n = candidate_n;
                    i += 1;
                    if natural_w >= avail_w {
                        break;
                    }
                }
                let h = if (sum_aspect * target_size + GAP * (n - 1) as f32) >= avail_w {
                    ((avail_w - GAP * (n - 1) as f32) / sum_aspect).max(1.0)
                } else {
                    target_size
                };
                let mut placed = Vec::with_capacity(n);
                let mut x = 0.0f32;
                for (offset, item) in items[start..start + n].iter().enumerate() {
                    let idx = start + offset;
                    let w = item.aspect() * h;
                    placed.push(PlacedItem {
                        idx,
                        x,
                        y: 0.0,
                        w,
                        h,
                    });
                    x += w + GAP;
                }
                let total_h = h + GAP;
                rows.push(JustRow {
                    y: pos,
                    h,
                    total_h,
                    items: placed,
                });
                pos += total_h;
            }
            (rows, pos, avail_w)
        }
        (Orientation::Vertical, FitMode::StrictSize) => {
            while i < items.len() {
                let a0 = items[i].aspect();
                let mut row_h = target_size;
                if a0 * row_h > avail_w {
                    row_h = (avail_w / a0).max(1.0);
                }
                let mut placed = Vec::new();
                let mut x = 0.0f32;
                while i < items.len() {
                    let a = items[i].aspect();
                    let w = a * row_h;
                    let gap = if placed.is_empty() { 0.0 } else { GAP };
                    if !placed.is_empty() && x + gap + w > avail_w + 0.01 {
                        break;
                    }
                    if placed.is_empty() && w > avail_w + 0.01 {
                        break;
                    }
                    x += gap;
                    placed.push(PlacedItem {
                        idx: i,
                        x,
                        y: 0.0,
                        w,
                        h: row_h,
                    });
                    x += w;
                    i += 1;
                }
                let side = ((avail_w - x) * 0.5).max(0.0);
                for p in &mut placed {
                    p.x += side;
                }
                let total_h = row_h + GAP;
                rows.push(JustRow {
                    y: pos,
                    h: row_h,
                    total_h,
                    items: placed,
                });
                pos += total_h;
            }
            (rows, pos, avail_w)
        }
        (Orientation::Horizontal, FitMode::FillWindow) => {
            while i < items.len() {
                let start = i;
                let mut sum_inv = 0.0f32;
                let mut n = 0usize;
                while i < items.len() {
                    let inv = 1.0 / items[i].aspect();
                    let candidate_n = n + 1;
                    let natural_h = (sum_inv + inv) * target_size + GAP * (candidate_n - 1) as f32;
                    sum_inv += inv;
                    n = candidate_n;
                    i += 1;
                    if natural_h >= avail_h {
                        break;
                    }
                }
                let col_w = if (sum_inv * target_size + GAP * (n - 1) as f32) >= avail_h {
                    ((avail_h - GAP * (n - 1) as f32) / sum_inv).max(1.0)
                } else {
                    target_size
                };
                let mut placed = Vec::with_capacity(n);
                let mut y = 0.0f32;
                for (offset, item) in items[start..start + n].iter().enumerate() {
                    let idx = start + offset;
                    let h = col_w / item.aspect();
                    placed.push(PlacedItem {
                        idx,
                        x: 0.0,
                        y,
                        w: col_w,
                        h,
                    });
                    y += h + GAP;
                }
                let total_w = col_w + GAP;
                rows.push(JustRow {
                    y: pos,
                    h: col_w,
                    total_h: total_w,
                    items: placed,
                });
                pos += total_w;
            }
            (rows, avail_h, pos)
        }
        (Orientation::Horizontal, FitMode::StrictSize) => {
            while i < items.len() {
                let a0 = items[i].aspect();
                let mut col_w = target_size;
                if col_w / a0 > avail_h {
                    col_w = (avail_h * a0).max(1.0);
                }
                let mut placed = Vec::new();
                let mut y = 0.0f32;
                while i < items.len() {
                    let a = items[i].aspect();
                    let h = col_w / a;
                    let gap = if placed.is_empty() { 0.0 } else { GAP };
                    if !placed.is_empty() && y + gap + h > avail_h + 0.01 {
                        break;
                    }
                    if placed.is_empty() && h > avail_h + 0.01 {
                        break;
                    }
                    y += gap;
                    placed.push(PlacedItem {
                        idx: i,
                        x: 0.0,
                        y,
                        w: col_w,
                        h,
                    });
                    y += h;
                    i += 1;
                }
                let top = ((avail_h - y) * 0.5).max(0.0);
                for p in &mut placed {
                    p.y += top;
                }
                let total_w = col_w + GAP;
                rows.push(JustRow {
                    y: pos,
                    h: col_w,
                    total_h: total_w,
                    items: placed,
                });
                pos += total_w;
            }
            (rows, avail_h, pos)
        }
    }
}


pub(crate) fn compute_masonry(
    items: &[MediaItem],
    avail_w: f32,
    avail_h: f32,
    target_size: f32,
    orientation: Orientation,
    fit: FitMode,
) -> (Vec<MasonryCard>, Vec<MasonryStrip>, f32, f32) {
    if items.is_empty() {
        return (Vec::new(), Vec::new(), 0.0, 0.0);
    }
    let mut raw = Vec::with_capacity(items.len());
    let total_h;
    let total_w;
    let band_axis_x;
    let band_size;
    if orientation == Orientation::Vertical {
        let (cols, col_w, offset_x) = match fit {
            FitMode::FillWindow => {
                let cols = (((avail_w + GAP) / (target_size.max(80.0) + GAP)).floor() as usize)
                    .clamp(1, 12);
                let col_w =
                    ((avail_w - GAP * (cols.saturating_sub(1)) as f32) / cols as f32).max(40.0);
                (cols, col_w, 0.0)
            }
            FitMode::StrictSize => {
                let col_w = target_size.max(40.0);
                let cols = (((avail_w + GAP) / (col_w + GAP)).floor() as usize).clamp(1, 12);
                let used = cols as f32 * col_w + GAP * (cols.saturating_sub(1)) as f32;
                (cols, col_w, ((avail_w - used) * 0.5).max(0.0))
            }
        };
        let mut col_y = vec![0.0f32; cols];
        for (idx, item) in items.iter().enumerate() {
            let mut best = 0usize;
            let mut best_y = col_y[0];
            for (c, &cy) in col_y.iter().enumerate().skip(1) {
                if cy < best_y {
                    best_y = cy;
                    best = c;
                }
            }
            let h = (col_w / item.aspect()).max(1.0);
            let x = offset_x + best as f32 * (col_w + GAP);
            let y = best_y;
            col_y[best] = y + h + GAP;
            raw.push(MasonryCard {
                idx,
                x,
                y,
                w: col_w,
                h,
            });
        }
        total_h = col_y.into_iter().fold(0.0f32, f32::max).max(1.0);
        total_w = avail_w;
        band_axis_x = false;
        band_size = MASONRY_STRIP_H;
    } else {
        // Horizontal masonry: fixed-height rows, items flow along X into the
        // shortest row; the content grows horizontally and scrolls along X.
        let (rows, row_h, offset_y) = match fit {
            FitMode::FillWindow => {
                let rows = (((avail_h + GAP) / (target_size.max(80.0) + GAP)).floor() as usize)
                    .clamp(1, 12);
                let row_h =
                    ((avail_h - GAP * (rows.saturating_sub(1)) as f32) / rows as f32).max(60.0);
                (rows, row_h, 0.0)
            }
            FitMode::StrictSize => {
                let row_h = target_size.max(60.0);
                let rows = (((avail_h + GAP) / (row_h + GAP)).floor() as usize).clamp(1, 12);
                let used = rows as f32 * row_h + GAP * (rows.saturating_sub(1)) as f32;
                (rows, row_h, ((avail_h - used) * 0.5).max(0.0))
            }
        };
        let mut row_x = vec![0.0f32; rows];
        for (idx, item) in items.iter().enumerate() {
            let mut best = 0usize;
            let mut best_x = row_x[0];
            for (r, &rx) in row_x.iter().enumerate().skip(1) {
                if rx < best_x {
                    best_x = rx;
                    best = r;
                }
            }
            let w = (item.aspect() * row_h).max(1.0);
            let x = best_x;
            let y = offset_y + best as f32 * (row_h + GAP);
            row_x[best] = x + w + GAP;
            raw.push(MasonryCard {
                idx,
                x,
                y,
                w,
                h: row_h,
            });
        }
        total_w = row_x.into_iter().fold(0.0f32, f32::max).max(1.0);
        total_h = avail_h;
        band_axis_x = true;
        band_size = MASONRY_BAND_W;
    }
    let strip_count = (band_size_span(band_axis_x, total_w, total_h) / band_size)
        .ceil()
        .max(1.0) as usize;
    let mut counts = vec![0usize; strip_count];
    for card in &raw {
        let axis = if band_axis_x { card.x } else { card.y };
        let s = ((axis / band_size).floor() as usize).min(strip_count - 1);
        counts[s] += 1;
    }
    let mut strips = Vec::with_capacity(strip_count);
    let mut cursor = vec![0usize; strip_count];
    let mut offset = 0usize;
    for s in 0..strip_count {
        let start_pos = s as f32 * band_size;
        let span = if band_axis_x { total_w } else { total_h };
        let width = if s + 1 == strip_count {
            (span - start_pos).max(1.0)
        } else {
            band_size
        };
        let start = offset;
        let end = start + counts[s];
        cursor[s] = start;
        offset = end;
        strips.push(MasonryStrip {
            y: start_pos,
            h: width,
            start,
            end,
        });
    }
    let mut cards = vec![
        MasonryCard {
            idx: 0,
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0
        };
        raw.len()
    ];
    for card in raw {
        let axis = if band_axis_x { card.x } else { card.y };
        let s = ((axis / band_size).floor() as usize).min(strip_count - 1);
        let slot = cursor[s];
        cards[slot] = card;
        cursor[s] = slot + 1;
    }
    (cards, strips, total_h, total_w)
}


pub(crate) fn band_size_span(horizontal: bool, total_w: f32, total_h: f32) -> f32 {
    if horizontal { total_w } else { total_h }
}


pub(crate) fn choose_media_spec(need_w: f32, need_h: f32) -> String {
    let need_w = if need_w.is_finite() && need_w > 0.0 {
        need_w
    } else {
        1.0
    };
    let need_h = if need_h.is_finite() && need_h > 0.0 {
        need_h
    } else {
        1.0
    };
    let mut best_cover: Option<(f32, String)> = None;
    let mut best_any: Option<(f32, String)> = None;
    for &size in SERVER_SIZES {
        let size_f = size as f32;
        for (direction, need) in [('w', need_w), ('h', need_h)] {
            let ratio = size_f / need;
            if best_any.as_ref().is_none_or(|(best, _)| ratio > *best) {
                best_any = Some((ratio, format!("{direction}{size}")));
            }
            if ratio >= 1.0 && best_cover.as_ref().is_none_or(|(best, _)| ratio < *best) {
                best_cover = Some((ratio, format!("{direction}{size}")));
            }
        }
    }
    best_cover
        .or(best_any)
        .map(|(_, spec)| spec)
        .unwrap_or_else(|| "w240".to_string())
}
