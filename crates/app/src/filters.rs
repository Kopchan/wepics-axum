//! Per-tab media sort/filter state and serialization to server query terms.
//!
//! Presets and semantics mirror the Vue client (`helpers/filters.ts`,
//! `stores/routerHandler.ts`, `components/panels/SortFilterPanel.vue`). The app
//! stores filter state per tab and turns it into the REST/IPC `type` and
//! `filter` query parameters on every media page request.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use wepics_protocol::RatingInfo;

pub const SIZE_MAX_MB: f32 = 2048.0;
pub const MEGAPIXELS_MAX: f32 = 100.0;
pub const PIXELS_MAX: f32 = 10000.0;
pub const RATIO_MAX: f32 = 8.0;
pub const PROPORTION_MIN: f32 = 1.0;
pub const PROPORTION_MAX: f32 = 64.0;
pub const PROPORTION_STEP: f32 = 0.5;

pub const MEDIA_TYPES: &[(&str, &str)] = &[
    ("img", "Image"),
    ("vid", "Video"),
    ("ani", "Animation"),
    ("aud", "Audio"),
    ("vec", "Vector"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RatingPolicy {
    #[default]
    Default,
    Show,
    Blur,
    Hide,
}

impl RatingPolicy {
    pub fn resolve(self, server_preset: Option<&str>) -> RatingPolicy {
        if self != RatingPolicy::Default {
            return self;
        }
        match server_preset.unwrap_or("show").trim().to_ascii_lowercase().as_str() {
            "hide" => RatingPolicy::Hide,
            "blur" => RatingPolicy::Blur,
            _ => RatingPolicy::Show,
        }
    }

}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AlbumExclusion {
    /// Canonical album hash sent to the server's `exclude` parameter.
    pub key: String,
    /// Display label shown in the capsule.
    pub label: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_enabled() -> bool {
    true
}

pub struct ResolutionPreset {
    pub value: &'static str,
    pub name: &'static str,
    pub badge: Option<&'static str>,
    pub width: u32,
    pub height: u32,
}

pub const RESOLUTION_PRESETS: &[ResolutionPreset] = &[
    ResolutionPreset { value: "any", name: "Any resolution", badge: None, width: 0, height: 0 },
    ResolutionPreset { value: "custom-sides", name: "Custom by axes", badge: None, width: 0, height: 0 },
    ResolutionPreset { value: "custom-axes", name: "Custom orientation-free", badge: None, width: 0, height: 0 },
    ResolutionPreset { value: "HD", name: "High Definition", badge: Some("HD"), width: 1280, height: 720 },
    ResolutionPreset { value: "FHD", name: "Full HD", badge: Some("FHD"), width: 1920, height: 1080 },
    ResolutionPreset { value: "QHD", name: "Quad HD", badge: Some("QHD"), width: 2560, height: 1440 },
    ResolutionPreset { value: "4K", name: "4K Ultra HD", badge: Some("4K"), width: 3840, height: 2160 },
    ResolutionPreset { value: "8K", name: "8K Ultra HD", badge: Some("8K"), width: 7680, height: 4320 },
    ResolutionPreset { value: "UWFHD", name: "UltraWide Full HD", badge: Some("UWFHD"), width: 2560, height: 1080 },
    ResolutionPreset { value: "UWQHD", name: "UltraWide Quad HD", badge: Some("UWQHD"), width: 3440, height: 1440 },
    ResolutionPreset { value: "UW5K", name: "UltraWide Ultra HD", badge: Some("UWUHD"), width: 5120, height: 2160 },
    ResolutionPreset { value: "DFHD", name: "Dual Full HD", badge: Some("DFHD"), width: 3840, height: 1080 },
    ResolutionPreset { value: "DQHD", name: "Dual Quad HD", badge: Some("DQHD"), width: 5120, height: 1440 },
    ResolutionPreset { value: "DUHD", name: "Dual Ultra HD", badge: Some("DUHD"), width: 7680, height: 2160 },
];

pub fn resolution_preset(value: &str) -> Option<&'static ResolutionPreset> {
    RESOLUTION_PRESETS
        .iter()
        .find(|preset| preset.value.eq_ignore_ascii_case(value.trim()))
}

pub struct RatioBadge {
    pub prefix: Option<&'static str>,
    pub numerator: &'static str,
    pub denominator: &'static str,
    pub suffix: Option<&'static str>,
}

pub struct RatioPreset {
    pub value: &'static str,
    pub name: &'static str,
    pub term: Option<&'static str>,
    pub badge: Option<RatioBadge>,
}

pub const RATIO_PRESETS: &[RatioPreset] = &[
    RatioPreset { value: "any", name: "Any ratio", term: None, badge: None },
    RatioPreset { value: "custom", name: "Custom range", term: None, badge: None },
    RatioPreset { value: "proportions", name: "Custom proportions", term: None, badge: None },
    RatioPreset { value: "portrait", name: "Portrait", term: Some("ratio:=<3:4"), badge: Some(RatioBadge { prefix: None, numerator: "3", denominator: "4", suffix: Some("+") }) },
    RatioPreset { value: "tall", name: "Tall strict", term: Some("ratio:9:16"), badge: Some(RatioBadge { prefix: None, numerator: "9", denominator: "16", suffix: None }) },
    RatioPreset { value: "tall+", name: "Tall or taller", term: Some("ratio:=<9:16"), badge: Some(RatioBadge { prefix: None, numerator: "9", denominator: "16", suffix: Some("+") }) },
    RatioPreset { value: "mobile", name: "Mobile", term: Some("ratio:=<9:20"), badge: Some(RatioBadge { prefix: Some("+"), numerator: "20", denominator: "9", suffix: None }) },
    RatioPreset { value: "square", name: "Square", term: Some("ratio:1:1"), badge: Some(RatioBadge { prefix: None, numerator: "1", denominator: "1", suffix: None }) },
    RatioPreset { value: "squarenear", name: "Square near", term: Some("ratio:0.95..1.05"), badge: Some(RatioBadge { prefix: Some("~"), numerator: "1", denominator: "1", suffix: Some("~") }) },
    RatioPreset { value: "landscape", name: "Landscape", term: Some("ratio:=>4:3"), badge: Some(RatioBadge { prefix: Some("+"), numerator: "4", denominator: "3", suffix: None }) },
    RatioPreset { value: "wide", name: "Wide strict", term: Some("ratio:16:9"), badge: Some(RatioBadge { prefix: None, numerator: "16", denominator: "9", suffix: None }) },
    RatioPreset { value: "wide+", name: "Wide or wider", term: Some("ratio:=>16:9"), badge: Some(RatioBadge { prefix: Some("+"), numerator: "16", denominator: "9", suffix: None }) },
    RatioPreset { value: "ultra", name: "UltraWide", term: Some("ratio:21:9"), badge: Some(RatioBadge { prefix: None, numerator: "21", denominator: "9", suffix: None }) },
    RatioPreset { value: "ultra+", name: "UltraWide or wider", term: Some("ratio:=>21:9"), badge: Some(RatioBadge { prefix: Some("+"), numerator: "21", denominator: "9", suffix: None }) },
    RatioPreset { value: "super", name: "Super UltraWide", term: Some("ratio:32:9"), badge: Some(RatioBadge { prefix: None, numerator: "32", denominator: "9", suffix: None }) },
    RatioPreset { value: "super+", name: "Super UltraWide or wider", term: Some("ratio:=>32:9"), badge: Some(RatioBadge { prefix: Some("+"), numerator: "32", denominator: "9", suffix: None }) },
];

pub fn ratio_preset(value: &str) -> Option<&'static RatioPreset> {
    RATIO_PRESETS.iter().find(|preset| preset.value == value.trim())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FilterState {
    pub types: Vec<String>,
    pub album_exclusions: Vec<AlbumExclusion>,
    pub ratings: BTreeMap<String, RatingPolicy>,
    pub unrated_rating: RatingPolicy,
    pub size_min_mb: f32,
    pub size_max_mb: f32,
    pub megapixels_min: f32,
    pub megapixels_max: f32,
    pub resolution_preset: String,
    pub resolution_strict: bool,
    pub resolution_orientation: String,
    pub width_min: f32,
    pub width_max: f32,
    pub height_min: f32,
    pub height_max: f32,
    pub resolution_min: f32,
    pub resolution_max: f32,
    pub short_side_min: f32,
    pub short_side_max: f32,
    pub ratio_preset: String,
    pub ratio_min: f32,
    pub ratio_max: f32,
    pub proportion_width: f32,
    pub proportion_width_high: Option<f32>,
    pub proportion_height: f32,
    pub proportion_height_high: Option<f32>,
}

impl Default for FilterState {
    fn default() -> Self {
        Self {
            types: Vec::new(),
            album_exclusions: Vec::new(),
            ratings: BTreeMap::new(),
            unrated_rating: RatingPolicy::Default,
            size_min_mb: 0.0,
            size_max_mb: SIZE_MAX_MB,
            megapixels_min: 0.0,
            megapixels_max: MEGAPIXELS_MAX,
            resolution_preset: "any".to_string(),
            resolution_strict: false,
            resolution_orientation: "sides".to_string(),
            width_min: 0.0,
            width_max: PIXELS_MAX,
            height_min: 0.0,
            height_max: PIXELS_MAX,
            resolution_min: 0.0,
            resolution_max: PIXELS_MAX,
            short_side_min: 0.0,
            short_side_max: PIXELS_MAX,
            ratio_preset: "any".to_string(),
            ratio_min: 0.0,
            ratio_max: RATIO_MAX,
            proportion_width: 16.0,
            proportion_width_high: Some(16.0),
            proportion_height: 9.0,
            proportion_height_high: Some(9.0),
        }
    }
}

impl FilterState {
    #[cfg(test)]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn proportion_width_range(&self) -> (f32, f32) {
        let low = self.proportion_width;
        let high = self.proportion_width_high.unwrap_or(low).max(low);
        (low, high)
    }

    pub fn proportion_height_range(&self) -> (f32, f32) {
        let low = self.proportion_height;
        let high = self.proportion_height_high.unwrap_or(low).max(low);
        (low, high)
    }

    /// Number of user-applied filter criteria for the titlebar badge.
    pub fn active_count(&self) -> usize {
        let mut count = 0usize;
        if self.media_type_param().is_some() {
            count += 1;
        }
        count += self
            .ratings
            .values()
            .filter(|policy| **policy != RatingPolicy::Default)
            .count();
        if self.unrated_rating != RatingPolicy::Default {
            count += 1;
        }
        if self.size_min_mb > 0.0 || self.size_max_mb < SIZE_MAX_MB {
            count += 1;
        }
        if self.megapixels_min > 0.0 || self.megapixels_max < MEGAPIXELS_MAX {
            count += 1;
        }
        if self.resolution_preset != "any" {
            count += 1;
        }
        if self.ratio_preset != "any" {
            count += 1;
        }
        count += self
            .album_exclusions
            .iter()
            .filter(|exclusion| exclusion.enabled)
            .count();
        count
    }

    pub fn normalized(mut self) -> Self {
        self.clamp();
        self.types.retain(|item| MEDIA_TYPES.iter().any(|(value, _)| value == item));
        let mut exclusions = Vec::new();
        for mut exclusion in std::mem::take(&mut self.album_exclusions) {
            exclusion.key = exclusion.key.trim().to_string();
            exclusion.label = exclusion.label.trim().to_string();
            if exclusion.key.is_empty() {
                continue;
            }
            if let Some(existing) = exclusions
                .iter_mut()
                .find(|existing: &&mut AlbumExclusion| existing.key == exclusion.key)
            {
                existing.enabled |= exclusion.enabled;
                if !exclusion.label.is_empty() {
                    existing.label = exclusion.label;
                }
            } else {
                exclusions.push(exclusion);
            }
        }
        self.album_exclusions = exclusions;
        self.ratings.retain(|_, policy| *policy != RatingPolicy::Default);
        if self.types.len() >= MEDIA_TYPES.len() {
            self.types.clear();
        }
        self
    }

    pub fn clamp(&mut self) {
        self.size_min_mb = clamp_finite(self.size_min_mb, 0.0, SIZE_MAX_MB).round();
        self.size_max_mb = clamp_finite(self.size_max_mb, 0.0, SIZE_MAX_MB).round();
        if self.size_min_mb > self.size_max_mb {
            self.size_min_mb = self.size_max_mb;
        }
        self.megapixels_min = round_to(clamp_finite(self.megapixels_min, 0.0, MEGAPIXELS_MAX), 1);
        self.megapixels_max = round_to(clamp_finite(self.megapixels_max, 0.0, MEGAPIXELS_MAX), 1);
        if self.megapixels_min > self.megapixels_max {
            self.megapixels_min = self.megapixels_max;
        }
        for value in [
            &mut self.width_min, &mut self.width_max,
            &mut self.height_min, &mut self.height_max,
            &mut self.resolution_min, &mut self.resolution_max,
            &mut self.short_side_min, &mut self.short_side_max,
        ] {
            *value = clamp_finite(*value, 0.0, PIXELS_MAX).round();
        }
        if self.width_min > self.width_max { self.width_min = self.width_max; }
        if self.height_min > self.height_max { self.height_min = self.height_max; }
        if self.resolution_min > self.resolution_max { self.resolution_min = self.resolution_max; }
        if self.short_side_min > self.short_side_max { self.short_side_min = self.short_side_max; }
        self.ratio_min = round_to(clamp_finite(self.ratio_min, 0.0, RATIO_MAX), 2);
        self.ratio_max = round_to(clamp_finite(self.ratio_max, 0.0, RATIO_MAX), 2);
        if self.ratio_min > self.ratio_max {
            self.ratio_min = self.ratio_max;
        }
        let width_low = snap_half(clamp_finite(
            self.proportion_width,
            PROPORTION_MIN,
            PROPORTION_MAX,
        ));
        let width_high = snap_half(clamp_finite(
            self.proportion_width_high.unwrap_or(width_low),
            PROPORTION_MIN,
            PROPORTION_MAX,
        ));
        self.proportion_width = width_low.min(width_high);
        self.proportion_width_high = Some(width_low.max(width_high));
        let height_low = snap_half(clamp_finite(
            self.proportion_height,
            PROPORTION_MIN,
            PROPORTION_MAX,
        ));
        let height_high = snap_half(clamp_finite(
            self.proportion_height_high.unwrap_or(height_low),
            PROPORTION_MIN,
            PROPORTION_MAX,
        ));
        self.proportion_height = height_low.min(height_high);
        self.proportion_height_high = Some(height_low.max(height_high));
        if resolution_preset(&self.resolution_preset).is_none() {
            self.resolution_preset = "any".to_string();
        } else if let Some(preset) = resolution_preset(&self.resolution_preset) {
            self.resolution_preset = preset.value.to_string();
        }
        if ratio_preset(&self.ratio_preset).is_none() {
            self.ratio_preset = "any".to_string();
        }
        if self.resolution_orientation != "wide" && self.resolution_orientation != "tall" {
            self.resolution_orientation = "sides".to_string();
        }
    }

    pub fn toggle_type(&mut self, code: &str) {
        if !MEDIA_TYPES.iter().any(|(value, _)| *value == code) {
            return;
        }
        if let Some(index) = self.types.iter().position(|item| item == code) {
            self.types.remove(index);
        } else {
            self.types.push(code.to_string());
        }
        if self.types.len() >= MEDIA_TYPES.len() {
            self.types.clear();
        }
    }

    /// Secondary-click (right-click) on a type capsule: an enabled type
    /// becomes the only selected type, while a disabled type selects every
    /// other type (excluding only the clicked one).
    pub fn context_toggle_type(&mut self, code: &str) {
        if !MEDIA_TYPES.iter().any(|(value, _)| *value == code) {
            return;
        }
        if self.type_selected(code) {
            self.types.clear();
            self.types.push(code.to_string());
        } else {
            self.types = MEDIA_TYPES
                .iter()
                .filter(|(value, _)| *value != code)
                .map(|(value, _)| (*value).to_string())
                .collect();
        }
    }

    pub fn add_album_exclusion(&mut self, key: &str, label: &str) {
        let key = key.trim();
        if key.is_empty() {
            return;
        }
        let label = label.trim();
        if let Some(existing) = self
            .album_exclusions
            .iter_mut()
            .find(|existing| existing.key == key)
        {
            existing.enabled = true;
            if !label.is_empty() {
                existing.label = label.to_string();
            }
        } else {
            self.album_exclusions.push(AlbumExclusion {
                key: key.to_string(),
                label: if label.is_empty() {
                    key.to_string()
                } else {
                    label.to_string()
                },
                enabled: true,
            });
        }
    }

    pub fn remove_album_exclusion(&mut self, key: &str) {
        self.album_exclusions.retain(|existing| existing.key != key);
    }

    pub fn toggle_album_exclusion(&mut self, key: &str) {
        if let Some(existing) = self
            .album_exclusions
            .iter_mut()
            .find(|existing| existing.key == key)
        {
            existing.enabled = !existing.enabled;
        }
    }

    pub fn exclude_param(&self) -> Option<String> {
        let keys: Vec<&str> = self
            .album_exclusions
            .iter()
            .filter(|exclusion| exclusion.enabled && !exclusion.key.trim().is_empty())
            .map(|exclusion| exclusion.key.as_str())
            .collect();
        if keys.is_empty() {
            None
        } else {
            Some(keys.join(","))
        }
    }

    pub fn type_selected(&self, code: &str) -> bool {
        self.types.iter().any(|item| item == code)
    }

    pub fn rating_policy(&self, rating: &RatingInfo) -> RatingPolicy {
        self.ratings
            .get(&rating.code)
            .copied()
            .unwrap_or_default()
            .resolve(Some(&rating.preset))
    }

    pub fn set_rating_policy(&mut self, code: &str, policy: RatingPolicy) {
        if policy == RatingPolicy::Default {
            self.ratings.remove(code);
        } else {
            self.ratings.insert(code.to_string(), policy);
        }
    }

    pub fn unrated_policy(&self) -> RatingPolicy {
        self.unrated_rating.resolve(None)
    }

    pub fn policy_for_level(&self, ratings: &[RatingInfo], level: Option<i64>) -> RatingPolicy {
        match level {
            None => self.unrated_policy(),
            Some(level) => ratings
                .iter()
                .find(|rating| rating.level == level)
                .map(|rating| self.rating_policy(rating))
                .unwrap_or(RatingPolicy::Show),
        }
    }

    pub fn media_type_param(&self) -> Option<String> {
        let selected: Vec<&str> = MEDIA_TYPES
            .iter()
            .map(|(value, _)| *value)
            .filter(|value| self.types.iter().any(|item| item == value))
            .collect();
        if selected.is_empty() || selected.len() >= MEDIA_TYPES.len() {
            return None;
        }
        Some(selected.join(","))
    }

    pub fn filter_param(&self, ratings: &[RatingInfo]) -> Option<String> {
        let mut terms: Vec<String> = Vec::new();
        let size = |value: f32| format!("{}M", format_number(f64::from(value), 2));
        push_range(&mut terms, "size", self.size_min_mb, self.size_max_mb, SIZE_MAX_MB, size);

        let mp = |value: f32| format_number(f64::from(value), 2);
        push_range(&mut terms, "mpixels", self.megapixels_min, self.megapixels_max, MEGAPIXELS_MAX, mp);

        let pixels = |value: f32| format!("{}", value.round() as i64);
        let preset = resolution_preset(&self.resolution_preset);
        if let Some(preset) = preset.filter(|preset| preset.width > 0 && preset.height > 0) {
            let long = preset.width.max(preset.height);
            let short = preset.width.min(preset.height);
            if self.resolution_strict {
                terms.push(format!("resolution:{long}"));
                terms.push(format!("shortside:{short}"));
            } else {
                terms.push(format!("resolution:>={long}"));
                terms.push(format!("shortside:>={short}"));
            }
            match self.resolution_orientation.as_str() {
                "wide" => terms.push("ratio:>=1".to_string()),
                "tall" => terms.push("ratio:<=1".to_string()),
                _ => {}
            }
        } else if self.resolution_preset == "custom-sides" {
            push_range(&mut terms, "width", self.width_min, self.width_max, PIXELS_MAX, pixels);
            push_range(&mut terms, "height", self.height_min, self.height_max, PIXELS_MAX, pixels);
        } else if self.resolution_preset == "custom-axes" {
            push_range(&mut terms, "resolution", self.resolution_min, self.resolution_max, PIXELS_MAX, pixels);
            push_range(&mut terms, "shortside", self.short_side_min, self.short_side_max, PIXELS_MAX, pixels);
        }

        if self.ratio_preset == "custom" {
            let ratio = |value: f32| format!("{:.2}", value);
            push_ratio_range(&mut terms, self.ratio_min, self.ratio_max, ratio);
        } else if self.ratio_preset == "proportions" {
            let (width_low, width_high) = self.proportion_width_range();
            let (height_low, height_high) = self.proportion_height_range();
            if (width_low - width_high).abs() < f32::EPSILON
                && (height_low - height_high).abs() < f32::EPSILON
            {
                let num = format_number(f64::from(width_low), 1);
                let den = format_number(f64::from(height_low), 1);
                terms.push(format!("ratio:{num}:{den}"));
            } else {
                let low = width_low / height_high;
                let high = width_high / height_low;
                let low_text = trim_decimal(f64::from(low), 4);
                let high_text = trim_decimal(f64::from(high), 4);
                if (low - high).abs() < 1e-6 {
                    terms.push(format!("ratio:{low_text}"));
                } else {
                    terms.push(format!("ratio:{low_text}..{high_text}"));
                }
            }
        } else if let Some(preset) = ratio_preset(&self.ratio_preset)
            && let Some(term) = preset.term
        {
            terms.push(term.to_string());
        }

        let hidden_levels: Vec<i64> = ratings
            .iter()
            .filter(|rating| self.rating_policy(rating) == RatingPolicy::Hide)
            .map(|rating| rating.level)
            .collect();
        let hide_unrated = self.unrated_policy() == RatingPolicy::Hide;
        if !hidden_levels.is_empty() || hide_unrated {
            let mut parts: Vec<String> = hidden_levels.iter().map(|level| level.to_string()).collect();
            if hide_unrated {
                parts.push("none".to_string());
            }
            terms.push(format!("-rating:{}", parts.join("/")));
        }

        if terms.is_empty() {
            None
        } else {
            Some(terms.join(","))
        }
    }
}

pub fn filter_range(
    field: &str,
    low: f32,
    high: f32,
    max: f32,
    format: impl Fn(f32) -> String,
) -> Option<String> {
    let has_lo = low > 0.0;
    let has_hi = high > 0.0 && high < max;
    if !has_lo && !has_hi {
        return None;
    }
    let lo = if has_lo { format(low) } else { String::new() };
    let hi = if has_hi { format(high) } else { String::new() };
    if has_lo && has_hi && (low - high).abs() < f32::EPSILON {
        return Some(format!("{field}:{lo}"));
    }
    Some(format!("{field}:{lo}..{hi}"))
}

fn push_range(
    terms: &mut Vec<String>,
    field: &str,
    low: f32,
    high: f32,
    max: f32,
    format: impl Fn(f32) -> String,
) {
    if let Some(term) = filter_range(field, low, high, max, format) {
        terms.push(term);
    }
}

fn push_ratio_range(
    terms: &mut Vec<String>,
    low: f32,
    high: f32,
    format: impl Fn(f32) -> String,
) {
    if let Some(term) = filter_range("ratio", low, high, RATIO_MAX, format) {
        terms.push(term);
    } else if low <= 0.0 && high >= RATIO_MAX {
        // Unbounded both ways: no ratio condition.
    } else if high <= 0.0 && low <= 0.0 {
        // An empty range can only match no positive ratio; keep the server filter
        // valid by asking for the smallest representable rounded ratio instead of
        // the invalid `ratio:..0.00`.
        terms.push("ratio:..0.01".to_string());
    }
}

pub fn log_position(value: f32, max: f32, log_min: f32, curve: f32) -> f32 {
    if value <= 0.0 || max <= log_min || log_min <= 0.0 {
        return 0.0;
    }
    let value = value.clamp(log_min, max);
    let normalized = (value / log_min).ln() / (max / log_min).ln();
    normalized.clamp(0.0, 1.0).powf(curve) * 1000.0
}

pub fn log_value(position: f32, is_low: bool, max: f32, log_min: f32, curve: f32) -> f32 {
    if is_low && position <= 10.0 {
        return 0.0;
    }
    if max <= log_min || log_min <= 0.0 {
        return 0.0;
    }
    let normalized = (position.clamp(0.0, 1000.0) / 1000.0).max(0.0);
    let log_position = normalized.powf(1.0 / curve.max(0.01));
    (log_min * (max / log_min).powf(log_position)).clamp(0.0, max)
}

pub fn format_number(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

pub fn trim_decimal(value: f64, decimals: usize) -> String {
    format_number(value, decimals)
}

pub fn format_size_label(value: f32) -> String {
    if value >= 1024.0 {
        format!("{} GiB", format_number(f64::from(value / 1024.0), 2))
    } else {
        format!("{} MiB", format_number(f64::from(value), 2))
    }
}

pub fn format_megapixels_label(value: f32) -> String {
    format!("{} MP", format_number(f64::from(value), 1))
}

pub fn format_pixels_label(value: f32) -> String {
    format!("{} px", value.round() as i64)
}

pub fn format_ratio_label(value: f32) -> String {
    format!("{value:.2}")
}

pub fn format_proportion(value: f32) -> String {
    format_number(f64::from(value), 1)
}

fn clamp_finite(value: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else if value.is_sign_negative() {
        min
    } else {
        max
    }
}

fn round_to(value: f32, decimals: i32) -> f32 {
    let factor = 10_f32.powi(decimals);
    (value * factor).round() / factor
}

fn snap_half(value: f32) -> f32 {
    ((value * 2.0).round() / 2.0).clamp(PROPORTION_MIN, PROPORTION_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rating(code: &str, level: i64, preset: &str) -> RatingInfo {
        RatingInfo {
            id: level,
            code: code.to_string(),
            name: code.to_string(),
            description: None,
            color: None,
            level,
            preset: preset.to_string(),
        }
    }

    fn ratings() -> Vec<RatingInfo> {
        vec![
            rating("G", 10, "show"),
            rating("PG12", 20, "show"),
            rating("R15", 30, "blur"),
            rating("R18", 40, "blur"),
            rating("R18G", 50, "hide"),
        ]
    }

    #[test]
    fn default_state_has_no_query_terms() {
        let state = FilterState::default();
        assert_eq!(state.media_type_param(), None);
        assert_eq!(state.filter_param(&[]), None);
        assert!(state.is_default());
    }

    #[test]
    fn active_count_reports_user_applied_filters() {
        let mut state = FilterState::default();
        assert_eq!(state.active_count(), 0);
        state.toggle_type("img");
        state.set_rating_policy("R15", RatingPolicy::Blur);
        state.unrated_rating = RatingPolicy::Hide;
        state.size_min_mb = 10.0;
        state.resolution_preset = "FHD".to_string();
        state.ratio_preset = "wide+".to_string();
        assert_eq!(state.active_count(), 6);
        state.toggle_type("img");
        assert_eq!(state.active_count(), 5);
    }

    #[test]
    fn context_toggle_type_solos_enabled_and_excludes_disabled() {
        let mut state = FilterState::default();
        // Default has no explicitly selected types; right-clicking a disabled
        // type selects every other type (excluding the clicked one).
        state.context_toggle_type("img");
        assert_eq!(state.media_type_param().as_deref(), Some("vid,ani,aud,vec"));
        assert!(!state.type_selected("img"));

        // Right-clicking an enabled type makes it the only selected type.
        state.context_toggle_type("vid");
        assert_eq!(state.types, vec!["vid".to_string()]);
        assert_eq!(state.media_type_param().as_deref(), Some("vid"));

        state.context_toggle_type("img");
        assert_eq!(
            state.types,
            vec!["vid".to_string(), "ani".to_string(), "aud".to_string(), "vec".to_string()]
        );
        assert_eq!(state.media_type_param().as_deref(), Some("vid,ani,aud,vec"));
    }

    #[test]
    fn album_exclusions_toggle_and_build_exclude_param() {
        let mut state = FilterState::default();
        state.add_album_exclusion("hash-a", "Album A");
        state.add_album_exclusion("hash-b", "Album B");
        assert_eq!(state.exclude_param().as_deref(), Some("hash-a,hash-b"));
        assert_eq!(state.active_count(), 2);
        state.toggle_album_exclusion("hash-a");
        assert_eq!(state.exclude_param().as_deref(), Some("hash-b"));
        assert_eq!(state.active_count(), 1);
        state.add_album_exclusion("hash-a", "Album A");
        assert_eq!(state.exclude_param().as_deref(), Some("hash-a,hash-b"));
        state.remove_album_exclusion("hash-a");
        assert_eq!(state.exclude_param().as_deref(), Some("hash-b"));
        assert_eq!(state.album_exclusions.len(), 1);
    }

    #[test]
    fn type_selection_resets_when_all_types_are_selected() {
        let mut state = FilterState::default();
        state.toggle_type("img");
        assert_eq!(state.media_type_param().as_deref(), Some("img"));
        state.toggle_type("vid");
        assert_eq!(state.media_type_param().as_deref(), Some("img,vid"));
        state.toggle_type("ani");
        state.toggle_type("aud");
        state.toggle_type("vec");
        assert!(state.types.is_empty());
        assert_eq!(state.media_type_param(), None);
    }

    #[test]
    fn serializes_ranges_with_infinity_at_max() {
        let state = FilterState {
            size_min_mb: 100.0,
            megapixels_min: 1.5,
            megapixels_max: 20.0,
            ..FilterState::default()
        };
        let filter = state.filter_param(&[]).unwrap();
        assert_eq!(filter, "size:100M..,mpixels:1.5..20");
    }

    #[test]
    fn serializes_fixed_resolution_strict_and_orientation() {
        let mut state = FilterState {
            resolution_preset: "FHD".to_string(),
            resolution_strict: true,
            resolution_orientation: "wide".to_string(),
            ..FilterState::default()
        };
        assert_eq!(
            state.filter_param(&[]).as_deref(),
            Some("resolution:1920,shortside:1080,ratio:>=1")
        );
        state.resolution_strict = false;
        state.resolution_orientation = "sides".to_string();
        assert_eq!(
            state.filter_param(&[]).as_deref(),
            Some("resolution:>=1920,shortside:>=1080")
        );
    }

    #[test]
    fn serializes_custom_resolution_and_ratio_ranges() {
        let mut state = FilterState {
            resolution_preset: "custom-sides".to_string(),
            width_min: 1000.0,
            height_max: 2000.0,
            ratio_preset: "custom".to_string(),
            ratio_min: 0.5,
            ..FilterState::default()
        };
        assert_eq!(
            state.filter_param(&[]).as_deref(),
            Some("width:1000..,height:..2000,ratio:0.50..")
        );
        state.ratio_preset = "proportions".to_string();
        state.proportion_width = 4.0;
        state.proportion_width_high = Some(4.0);
        state.proportion_height = 3.0;
        state.proportion_height_high = Some(3.0);
        state.resolution_preset = "custom-axes".to_string();
        state.resolution_min = 1920.0;
        state.short_side_max = 1080.0;
        assert_eq!(
            state.filter_param(&[]).as_deref(),
            Some("resolution:1920..,shortside:..1080,ratio:4:3")
        );
    }

    #[test]
    fn serializes_proportion_ranges_as_ratio_ranges() {
        let state = FilterState {
            ratio_preset: "proportions".to_string(),
            proportion_width: 10.0,
            proportion_width_high: Some(16.0),
            proportion_height: 9.0,
            proportion_height_high: Some(9.0),
            ..FilterState::default()
        };
        let filter = state.filter_param(&[]).unwrap();
        assert!(filter.starts_with("ratio:1.1111..1.7778") || filter.starts_with("ratio:1.111.."), "{filter}");
        assert_eq!(state.proportion_width_range(), (10.0, 16.0));
        assert_eq!(state.proportion_height_range(), (9.0, 9.0));
    }

    #[test]
    fn serializes_ratio_presets_verbatim() {
        let state = FilterState {
            ratio_preset: "wide+".to_string(),
            ..FilterState::default()
        };
        assert_eq!(state.filter_param(&[]).as_deref(), Some("ratio:=>16:9"));
    }

    #[test]
    fn rating_defaults_use_server_presets_and_explicit_hide_excludes() {
        let all_default = FilterState::default();
        assert_eq!(all_default.filter_param(&ratings()).as_deref(), Some("-rating:50"));
        assert_eq!(all_default.rating_policy(&ratings()[4]), RatingPolicy::Hide);
        assert_eq!(all_default.rating_policy(&ratings()[2]), RatingPolicy::Blur);
        assert_eq!(all_default.unrated_policy(), RatingPolicy::Show);

        let mut state = FilterState::default();
        state.set_rating_policy("G", RatingPolicy::Blur);
        state.set_rating_policy("R18G", RatingPolicy::Show);
        state.unrated_rating = RatingPolicy::Hide;
        assert_eq!(state.filter_param(&ratings()).as_deref(), Some("-rating:none"));
        state.set_rating_policy("R15", RatingPolicy::Hide);
        assert_eq!(
            state.filter_param(&ratings()).as_deref(),
            Some("-rating:30/none")
        );
    }

    #[test]
    fn log_slider_round_trips_endpoints() {
        for (value, max, log_min, curve) in [
            (0.0_f32, SIZE_MAX_MB, 1.0_f32, 1.0_f32),
            (1.0, SIZE_MAX_MB, 1.0, 1.0),
            (1024.0, SIZE_MAX_MB, 1.0, 1.0),
            (SIZE_MAX_MB, SIZE_MAX_MB, 1.0, 1.0),
            (0.01, MEGAPIXELS_MAX, 0.01, 1.2),
            (MEGAPIXELS_MAX, MEGAPIXELS_MAX, 0.01, 1.2),
            (0.01, RATIO_MAX, 0.01, 1.0),
            (RATIO_MAX, RATIO_MAX, 0.01, 1.0),
        ] {
            let position = log_position(value, max, log_min, curve);
            let is_low = value == 0.0;
            let back = log_value(position, is_low, max, log_min, curve);
            assert!(
                (back - value).abs() <= value.max(1.0) * 0.02,
                "{value} -> {position} -> {back}"
            );
        }
        assert_eq!(log_value(0.0, true, 2048.0, 1.0, 1.0), 0.0);
        assert_eq!(log_value(10.0, true, 2048.0, 1.0, 1.0), 0.0);
    }
}
