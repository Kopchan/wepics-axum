//! Danbooru-style meta filters for media.
//!
//! The `filter` / `mfilter` query parameters accept a comma-separated list of
//! `field:value` conditions. Every condition must match (AND). A leading `-`
//! negates a condition, and negating a nullable field also matches rows where
//! the field is `NULL`.
//!
//! Values support `=`, `<`, `<=`, `>`, `>=`, `A..B`, `A...B`, `A..`, `..B` and
//! an approximate form `value~N%`. Sizes accept `K`/`M`/`G` (binary), counts
//! accept `K`/`M`/`B` (decimal), durations accept `s`/`m`/`h` and `mm:ss`
//! timecodes.

use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::error::AppError;
use crate::models::MediaType;

use super::types::{media_type_db, parse_media_types};

/// Upper bound on the number of conditions in one `filter`.
const MAX_FILTERS: usize = 64;

/// Markdown shown by Swagger UI for `filter` / `mfilter`.
pub const FILTER_DESCRIPTION: &str = "\
Danbooru-style meta filter. Conditions are comma-separated and ANDed; prefix `-` to negate one.\n\
\n\
**Fields:** `width`, `height`, `resolution` (max axis), `shortside` (min axis), `pixels`, `mpixels`, `size` (`filesize`), `ratio`, `date`, `duration`, `framerate`, `frames` (`frame_count`), `bitrate`, `rating` (`rating_level`), `type`, `ext` (`filetype`), `hash`.\n\
\n\
**Operators:** `100`, `100..200`, `100...200`, `100..`, `..200`, `<`, `<=` (`=<`), `>`, `>=` (`=>`). A plain number is exact; add `~N%` for an approximate match (`duration:30~5%`).\n\
\n\
**Units:** counts use `K`/`M`/`B` (1000-based); sizes use `K`/`M`/`G` (1024-based); durations accept `s`, `m`, `h`, `mm:ss`; ratios accept `16:9`, `16/9` or `1.78` and are compared rounded to two decimals.\n\
\n\
**Lists:** `type` and `ext` take `/`-separated values, e.g. `type:img/vid`, `ext:jpg/png`.\n\
\n\
**Negation:** negating a nullable field also matches rows where it is missing, so `-date:2024-01-01..2024-12-31` keeps undated files.\n\
\n\
**Examples:** `pixels:>5M`, `size:<=1M`, `ratio:>=16:9`, `-date:2024-01-01..2024-12-31`, `duration:30~5%`.";

/// Markdown shown by Swagger UI for `exclude` / `mexclude`.
pub const EXCLUDE_DESCRIPTION: &str = "\
Comma-separated album hashes or aliases. Each album and its whole subtree are removed from a nested selection; requires `nest=true` on `/media`, or an enabled `mnest` layer on `/album` and `/childs`. Unknown albums return `400`.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilterField {
    Width,
    Height,
    Resolution,
    ShortSide,
    Pixels,
    Mpixels,
    Size,
    Ratio,
    Date,
    Duration,
    Framerate,
    Frames,
    Bitrate,
    Rating,
    Type,
    Ext,
    Hash,
}

impl FilterField {
    fn parse(key: &str) -> Option<Self> {
        Some(match key.trim().to_ascii_lowercase().as_str() {
            "width" => Self::Width,
            "height" => Self::Height,
            "resolution" | "longside" | "long_side" | "maxside" | "max_side" => Self::Resolution,
            "shortside" | "short_side" | "minsize" | "min_side" => Self::ShortSide,
            "pixels" => Self::Pixels,
            "mpixels" => Self::Mpixels,
            "size" | "filesize" => Self::Size,
            "ratio" => Self::Ratio,
            "date" => Self::Date,
            "duration" => Self::Duration,
            "framerate" | "fps" => Self::Framerate,
            "frames" | "frame_count" | "frame-count" => Self::Frames,
            "bitrate" => Self::Bitrate,
            "rating" | "rating_level" | "rating-level" => Self::Rating,
            "type" => Self::Type,
            "ext" | "filetype" | "extension" => Self::Ext,
            "hash" => Self::Hash,
            _ => return None,
        })
    }

    fn is_numeric(self) -> bool {
        !matches!(self, Self::Type | Self::Ext | Self::Hash | Self::Date)
    }
}

#[derive(Debug, Clone)]
struct DateBound {
    instant: DateTime<Utc>,
    /// A date without a time covers the whole UTC day.
    whole_day: bool,
}

impl DateBound {
    fn end(&self) -> DateTime<Utc> {
        if self.whole_day {
            self.instant + ChronoDuration::days(1)
        } else {
            self.instant
        }
    }
}

#[derive(Debug, Clone)]
enum FilterValue {
    Int(i64),
    Float(f64),
    Date(DateBound),
    Types(Vec<MediaType>),
    Exts(Vec<String>),
    Hashes(Vec<String>),
    /// Age-rating levels; `None` represents unrated media.
    RatingLevels(Vec<Option<i64>>),
}

#[derive(Debug, Clone)]
enum FilterOp {
    Eq(FilterValue),
    Lt(FilterValue),
    Le(FilterValue),
    Gt(FilterValue),
    Ge(FilterValue),
    Range {
        lo: Option<FilterValue>,
        hi: Option<FilterValue>,
        exclusive_hi: bool,
    },
    Approx {
        value: f64,
        percent: f64,
    },
}

/// One parsed condition of a `filter` parameter.
#[derive(Debug, Clone)]
pub struct MediaFilter {
    field: FilterField,
    negated: bool,
    op: FilterOp,
}

/// Parses a `filter`/`mfilter` string. An empty value means "no filters".
pub fn parse_filters(raw: Option<&str>) -> Result<Vec<MediaFilter>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(Vec::new());
    };

    let mut filters = Vec::new();
    for term in raw
        .split(',')
        .map(str::trim)
        .filter(|term| !term.is_empty())
    {
        filters.push(parse_term(term)?);
        if filters.len() > MAX_FILTERS {
            return Err(AppError::BadRequest(format!(
                "too many filters, at most {MAX_FILTERS} are allowed"
            )));
        }
    }
    Ok(filters)
}

fn parse_term(term: &str) -> Result<MediaFilter, AppError> {
    let (negated, rest) = match term.strip_prefix('-') {
        Some(rest) if !rest.is_empty() => (true, rest),
        _ => (false, term),
    };

    let (key, value) = rest
        .split_once(':')
        .ok_or_else(|| invalid(term, "expected `field:value`"))?;
    if value.is_empty() {
        return Err(invalid(term, "empty value"));
    }

    let field =
        FilterField::parse(key).ok_or_else(|| invalid(term, &format!("unknown field `{key}`")))?;

    let op = match field {
        FilterField::Type => FilterOp::Eq(FilterValue::Types(parse_types(value)?)),
        FilterField::Ext => FilterOp::Eq(FilterValue::Exts(parse_exts(value)?)),
        FilterField::Hash => FilterOp::Eq(FilterValue::Hashes(parse_hashes(value)?)),
        FilterField::Rating if rating_is_list(value) => {
            FilterOp::Eq(FilterValue::RatingLevels(parse_rating_levels(value)?))
        }
        _ => parse_numeric_term(field, value, term)?,
    };

    Ok(MediaFilter { field, negated, op })
}

fn parse_numeric_term(field: FilterField, value: &str, term: &str) -> Result<FilterOp, AppError> {
    if let Some((base, percent)) = value.rsplit_once('~') {
        let Some(percent) = percent.strip_suffix('%') else {
            return Err(invalid(term, "expected an approximate value like `30~5%`"));
        };
        if !field.is_numeric() {
            return Err(invalid(term, "`~` is only supported for numeric fields"));
        }
        let percent: f64 = percent
            .trim()
            .parse()
            .map_err(|_| invalid(term, "invalid percentage"))?;
        if !(0.1..=100.0).contains(&percent) {
            return Err(invalid(term, "percentage must be between 0.1 and 100"));
        }
        let value = parse_value(field, base.trim())?;
        let value = numeric_value(&value).ok_or_else(|| invalid(term, "not a numeric value"))?;
        return Ok(FilterOp::Approx { value, percent });
    }

    if let Some((lo, hi, exclusive_hi)) = split_range(value) {
        if lo.is_empty() && hi.is_empty() {
            return Err(invalid(term, "empty range"));
        }
        let lo = if lo.is_empty() {
            None
        } else {
            Some(parse_value(field, lo)?)
        };
        let hi = if hi.is_empty() {
            None
        } else {
            Some(parse_value(field, hi)?)
        };
        let (lo, hi) = order_bounds(lo, hi);
        return Ok(FilterOp::Range {
            lo,
            hi,
            exclusive_hi,
        });
    }

    let (op, rest) = if let Some(rest) = value.strip_prefix("=>") {
        (FilterOpKind::Ge, rest)
    } else if let Some(rest) = value.strip_prefix("=<") {
        (FilterOpKind::Le, rest)
    } else if let Some(rest) = value.strip_prefix(">=") {
        (FilterOpKind::Ge, rest)
    } else if let Some(rest) = value.strip_prefix("<=") {
        (FilterOpKind::Le, rest)
    } else if let Some(rest) = value.strip_prefix('>') {
        (FilterOpKind::Gt, rest)
    } else if let Some(rest) = value.strip_prefix('<') {
        (FilterOpKind::Lt, rest)
    } else if let Some(rest) = value.strip_prefix('=') {
        (FilterOpKind::Eq, rest)
    } else {
        (FilterOpKind::Eq, value)
    };

    if rest.is_empty() {
        return Err(invalid(term, "missing value after the operator"));
    }

    let parsed = parse_value(field, rest)?;
    Ok(match op {
        FilterOpKind::Eq => FilterOp::Eq(parsed),
        FilterOpKind::Lt => FilterOp::Lt(parsed),
        FilterOpKind::Le => FilterOp::Le(parsed),
        FilterOpKind::Gt => FilterOp::Gt(parsed),
        FilterOpKind::Ge => FilterOp::Ge(parsed),
    })
}

enum FilterOpKind {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}

/// Splits `A..B`, `A...B`, `A..` or `..B`; `...` wins over `..`.
fn split_range(value: &str) -> Option<(&str, &str, bool)> {
    if let Some(index) = value.find("...") {
        return Some((&value[..index], &value[index + 3..], true));
    }
    value
        .find("..")
        .map(|index| (&value[..index], &value[index + 2..], false))
}

fn order_bounds(
    lo: Option<FilterValue>,
    hi: Option<FilterValue>,
) -> (Option<FilterValue>, Option<FilterValue>) {
    if let (Some(lo_value), Some(hi_value)) = (&lo, &hi)
        && let (Some(lo_number), Some(hi_number)) =
            (numeric_value(lo_value), numeric_value(hi_value))
        && lo_number > hi_number
    {
        return (Some(hi_value.clone()), Some(lo_value.clone()));
    }
    (lo, hi)
}

fn parse_value(field: FilterField, raw: &str) -> Result<FilterValue, AppError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(AppError::BadRequest("empty filter value".into()));
    }

    Ok(match field {
        FilterField::Width
        | FilterField::Height
        | FilterField::Resolution
        | FilterField::ShortSide
        | FilterField::Pixels
        | FilterField::Frames
        | FilterField::Rating => FilterValue::Int(parse_count(raw)?),
        FilterField::Size => FilterValue::Int(parse_size(raw)?),
        FilterField::Mpixels | FilterField::Framerate => FilterValue::Float(parse_float(raw)?),
        FilterField::Bitrate => FilterValue::Float(parse_bitrate(raw)?),
        FilterField::Duration => FilterValue::Float(parse_duration(raw)?),
        FilterField::Ratio => FilterValue::Float(parse_ratio(raw)?),
        FilterField::Date => FilterValue::Date(parse_date(raw)?),
        FilterField::Type => FilterValue::Types(parse_types(raw)?),
        FilterField::Ext => FilterValue::Exts(parse_exts(raw)?),
        FilterField::Hash => FilterValue::Hashes(parse_hashes(raw)?),
    })
}

fn numeric_value(value: &FilterValue) -> Option<f64> {
    match value {
        FilterValue::Int(value) => Some(*value as f64),
        FilterValue::Float(value) => Some(*value),
        FilterValue::Date(value) => Some(value.instant.timestamp() as f64),
        FilterValue::Types(_)
        | FilterValue::Exts(_)
        | FilterValue::Hashes(_)
        | FilterValue::RatingLevels(_) => None,
    }
}

fn parse_count(raw: &str) -> Result<i64, AppError> {
    let (number, suffix) = split_suffix(raw)?;
    let multiplier = match suffix.to_ascii_uppercase().as_str() {
        "" => 1.0,
        "K" => 1_000.0,
        "M" => 1_000_000.0,
        "B" => 1_000_000_000.0,
        _ => {
            return Err(AppError::BadRequest(format!(
                "invalid count `{raw}`, expected a K, M or B suffix"
            )));
        }
    };

    let value = number * multiplier;
    if (value.round() - value).abs() > 1e-9 {
        return Err(AppError::BadRequest(format!(
            "invalid count `{raw}`, expected an integer"
        )));
    }
    Ok(value.round() as i64)
}

fn parse_size(raw: &str) -> Result<i64, AppError> {
    let (number, suffix) = split_suffix(raw)?;
    let multiplier = match suffix.to_ascii_uppercase().as_str() {
        "" | "B" => 1.0,
        "K" | "KB" => 1024.0,
        "M" | "MB" => 1024.0 * 1024.0,
        "G" | "GB" => 1024.0 * 1024.0 * 1024.0,
        _ => {
            return Err(AppError::BadRequest(format!(
                "invalid size `{raw}`, expected a K, M or G suffix"
            )));
        }
    };

    Ok((number * multiplier).round() as i64)
}

fn parse_float(raw: &str) -> Result<f64, AppError> {
    let (number, suffix) = split_suffix(raw)?;
    if !suffix.is_empty() {
        return Err(AppError::BadRequest(format!(
            "invalid number `{raw}`, expected no suffix"
        )));
    }
    Ok(number)
}

fn parse_bitrate(raw: &str) -> Result<f64, AppError> {
    let (number, suffix) = split_suffix(raw)?;
    let multiplier = match suffix.to_ascii_uppercase().as_str() {
        "" => 1.0,
        "K" => 1_000.0,
        "M" => 1_000_000.0,
        "B" => 1_000_000_000.0,
        _ => {
            return Err(AppError::BadRequest(format!(
                "invalid bitrate `{raw}`, expected a K, M or B suffix"
            )));
        }
    };
    Ok(number * multiplier)
}

/// Splits a leading number from an optional alphabetic suffix.
fn split_suffix(raw: &str) -> Result<(f64, &str), AppError> {
    let raw = raw.trim();
    let index = raw
        .find(|character: char| character.is_ascii_alphabetic())
        .unwrap_or(raw.len());
    let (number, suffix) = raw.split_at(index);
    let number: f64 = number.trim().parse().map_err(|_| {
        AppError::BadRequest(format!(
            "invalid number `{raw}`, expected a non-negative number"
        ))
    })?;
    if !number.is_finite() || number < 0.0 {
        return Err(AppError::BadRequest(format!(
            "invalid number `{raw}`, expected a non-negative number"
        )));
    }
    Ok((number, suffix))
}

/// Seconds. Accepts `90`, `90s`, `1m30s`, `2h` and `1:30` / `1:02:03`.
fn parse_duration(raw: &str) -> Result<f64, AppError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(AppError::BadRequest("empty duration".into()));
    }

    if raw.contains(':') {
        let parts: Vec<&str> = raw.split(':').collect();
        let parse = |part: &str| -> Result<f64, AppError> {
            part.parse::<f64>().map_err(|_| {
                AppError::BadRequest(format!("invalid duration `{raw}`, expected a timecode"))
            })
        };
        return match parts.as_slice() {
            [minutes, seconds] => {
                let minutes = parse(minutes)?;
                let seconds = parse(seconds)?;
                if seconds >= 60.0 {
                    return Err(AppError::BadRequest(format!(
                        "invalid duration `{raw}`, seconds must be below 60"
                    )));
                }
                Ok(minutes * 60.0 + seconds)
            }
            [hours, minutes, seconds] => {
                let hours = parse(hours)?;
                let minutes = parse(minutes)?;
                let seconds = parse(seconds)?;
                if minutes >= 60.0 || seconds >= 60.0 {
                    return Err(AppError::BadRequest(format!(
                        "invalid duration `{raw}`, minutes and seconds must be below 60"
                    )));
                }
                Ok(hours * 3600.0 + minutes * 60.0 + seconds)
            }
            _ => Err(AppError::BadRequest(format!(
                "invalid duration `{raw}`, expected `mm:ss` or `hh:mm:ss`"
            ))),
        };
    }

    let mut total = 0.0;
    let mut rest = raw;
    while !rest.is_empty() {
        let number_end = rest
            .find(|character: char| !(character.is_ascii_digit() || character == '.'))
            .unwrap_or(rest.len());
        if number_end == 0 {
            return Err(AppError::BadRequest(format!(
                "invalid duration `{raw}`, expected a number"
            )));
        }
        let number: f64 = rest[..number_end].parse().map_err(|_| {
            AppError::BadRequest(format!("invalid duration `{raw}`, expected a number"))
        })?;
        rest = &rest[number_end..];

        let unit_end = rest
            .find(|character: char| character.is_ascii_digit() || character == '.')
            .unwrap_or(rest.len());
        let unit = &rest[..unit_end];
        rest = &rest[unit_end..];

        let multiplier = match unit.to_ascii_lowercase().as_str() {
            "" | "s" => 1.0,
            "m" => 60.0,
            "h" => 3600.0,
            _ => {
                return Err(AppError::BadRequest(format!(
                    "invalid duration `{raw}`, expected s, m or h"
                )));
            }
        };
        total += number * multiplier;
    }

    Ok(total)
}

/// A width/height ratio rounded to two decimals, like Danbooru.
fn parse_ratio(raw: &str) -> Result<f64, AppError> {
    let raw = raw.trim();
    let value = if let Some((numerator, denominator)) =
        raw.split_once(':').or_else(|| raw.split_once('/'))
    {
        let numerator: f64 = numerator.trim().parse().map_err(|_| {
            AppError::BadRequest(format!("invalid ratio `{raw}`, expected `16:9` or `1.78`"))
        })?;
        let denominator: f64 = denominator.trim().parse().map_err(|_| {
            AppError::BadRequest(format!("invalid ratio `{raw}`, expected `16:9` or `1.78`"))
        })?;
        if denominator == 0.0 {
            return Err(AppError::BadRequest(format!(
                "invalid ratio `{raw}`, denominator must not be zero"
            )));
        }
        numerator / denominator
    } else {
        raw.parse::<f64>().map_err(|_| {
            AppError::BadRequest(format!("invalid ratio `{raw}`, expected `16:9` or `1.78`"))
        })?
    };

    if !value.is_finite() || value <= 0.0 {
        return Err(AppError::BadRequest(format!(
            "invalid ratio `{raw}`, expected a positive number"
        )));
    }

    Ok((value * 100.0).round() / 100.0)
}

fn parse_date(raw: &str) -> Result<DateBound, AppError> {
    let raw = raw.trim();
    if let Ok(value) = DateTime::parse_from_rfc3339(raw) {
        return Ok(DateBound {
            instant: value.with_timezone(&Utc),
            whole_day: false,
        });
    }

    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Ok(DateBound {
            instant: Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).expect("valid midnight")),
            whole_day: true,
        });
    }

    for format in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(value) = NaiveDateTime::parse_from_str(raw, format) {
            return Ok(DateBound {
                instant: Utc.from_utc_datetime(&value),
                whole_day: false,
            });
        }
    }

    Err(AppError::BadRequest(format!(
        "invalid date `{raw}`, expected `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM:SS`"
    )))
}

fn parse_types(raw: &str) -> Result<Vec<MediaType>, AppError> {
    let list = raw.replace('/', ",");
    let types = parse_media_types(Some(&list))?;
    if types.is_empty() {
        return Err(AppError::BadRequest(format!("invalid media type `{raw}`")));
    }
    Ok(types)
}

fn parse_exts(raw: &str) -> Result<Vec<String>, AppError> {
    let mut exts = Vec::new();
    for part in raw.split('/') {
        let ext = part.trim().trim_start_matches('.').to_ascii_lowercase();
        if ext.is_empty()
            || !ext
                .chars()
                .all(|character| character.is_ascii_alphanumeric())
        {
            return Err(AppError::BadRequest(format!(
                "invalid extension `{part}`, expected letters or digits"
            )));
        }
        if !exts.contains(&ext) {
            exts.push(ext);
        }
    }
    Ok(exts)
}

fn parse_hashes(raw: &str) -> Result<Vec<String>, AppError> {
    let mut hashes = Vec::new();
    for part in raw.split('/') {
        let hash = part.trim();
        if hash.is_empty()
            || hash.len() > 128
            || !hash.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '-' || character == '_'
            })
        {
            return Err(AppError::BadRequest(format!("invalid media hash `{part}`")));
        }
        if !hashes.iter().any(|existing| existing == hash) {
            hashes.push(hash.to_string());
        }
    }
    Ok(hashes)
}

fn rating_is_list(raw: &str) -> bool {
    if raw.contains('/') {
        return true;
    }
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "none" | "null" | "unrated"
    )
}

fn parse_rating_levels(raw: &str) -> Result<Vec<Option<i64>>, AppError> {
    let mut levels = Vec::new();
    for part in raw.split('/') {
        let part = part.trim();
        if part.is_empty() {
            return Err(AppError::BadRequest(format!(
                "invalid rating list `{raw}`, empty entry"
            )));
        }
        let level = match part.to_ascii_lowercase().as_str() {
            "none" | "null" | "unrated" => None,
            _ => {
                let level: i64 = part.parse().map_err(|_| {
                    AppError::BadRequest(format!(
                        "invalid rating `{part}`, expected a numeric level or `none`"
                    ))
                })?;
                if level < 0 {
                    return Err(AppError::BadRequest(format!(
                        "invalid rating `{part}`, expected a non-negative level"
                    )));
                }
                Some(level)
            }
        };
        if !levels.contains(&level) {
            levels.push(level);
        }
    }
    if levels.is_empty() {
        return Err(AppError::BadRequest(format!("invalid rating list `{raw}`")));
    }
    Ok(levels)
}

const RATING_SQL: &str = "COALESCE(media.rating_level, \
    (SELECT album.rating_level FROM albums album WHERE album.id = media.album_id))";

fn invalid(term: &str, reason: &str) -> AppError {
    AppError::BadRequest(format!("invalid filter `{term}`: {reason}"))
}

/// Resolves `exclude`/`mexclude` album hashes to the ids of those albums and
/// all of their descendants.
pub async fn resolve_exclude(pool: &SqlitePool, raw: Option<&str>) -> Result<Vec<i64>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(Vec::new());
    };

    let mut hashes = Vec::new();
    for part in raw
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        if !hashes.iter().any(|existing| existing == part) {
            hashes.push(part.to_string());
        }
    }
    if hashes.is_empty() {
        return Ok(Vec::new());
    }
    if hashes.len() > MAX_FILTERS {
        return Err(AppError::BadRequest(format!(
            "too many excluded albums, at most {MAX_FILTERS} are allowed"
        )));
    }

    let mut roots = Vec::new();
    for reference in &hashes {
        match crate::resolvers::resolve_album_by_hash_or_alias(pool, reference).await? {
            Some(album) => roots.push(album.id),
            None => {
                return Err(AppError::BadRequest(format!(
                    "unknown album `{reference}` in exclude"
                )));
            }
        }
    }

    let mut builder = QueryBuilder::<Sqlite>::new(
        "WITH RECURSIVE tree(id) AS (SELECT id FROM albums WHERE id IN (",
    );
    for (index, id) in roots.iter().enumerate() {
        if index > 0 {
            builder.push(", ");
        }
        builder.push_bind(*id);
    }
    builder.push(
        ") UNION SELECT albums.id FROM albums JOIN tree \
         ON albums.parent_id = tree.id AND albums.deleted_at IS NULL) \
         SELECT id FROM tree",
    );

    Ok(builder.build_query_scalar().fetch_all(pool).await?)
}

/// Appends `AND (...)` clauses for every parsed filter on active media.
pub fn push_media_filters(builder: &mut QueryBuilder<Sqlite>, filters: &[MediaFilter]) {
    builder.push(" AND media.deleted_at IS NULL");
    push_media_filter_conditions(builder, filters);
}

/// Appends filter conditions without the active-row guard, so change counters
/// can also match soft-deleted rows.
pub fn push_media_filters_any_state(
    builder: &mut QueryBuilder<Sqlite>,
    filters: &[MediaFilter],
) {
    push_media_filter_conditions(builder, filters);
}

fn push_media_filter_conditions(builder: &mut QueryBuilder<Sqlite>, filters: &[MediaFilter]) {
    for filter in filters {
        builder.push(" AND (");
        push_condition(builder, filter);
        builder.push(")");
    }
}

/// Appends `AND media.album_id NOT IN (...)` for excluded subtrees.
pub fn push_media_exclude(builder: &mut QueryBuilder<Sqlite>, album_ids: &[i64]) {
    if album_ids.is_empty() {
        return;
    }

    builder.push(" AND media.album_id NOT IN (");
    for (index, id) in album_ids.iter().enumerate() {
        if index > 0 {
            builder.push(", ");
        }
        builder.push_bind(*id);
    }
    builder.push(")");
}

fn push_condition(builder: &mut QueryBuilder<Sqlite>, filter: &MediaFilter) {
    if filter.negated {
        if filter.field == FilterField::Rating
            && let FilterOp::Eq(FilterValue::RatingLevels(levels)) = &filter.op
        {
            push_rating_levels_negated(builder, levels);
            return;
        }
        match null_expression(filter.field) {
            Some(null) => {
                builder.push("(").push(null).push(" OR NOT (");
                push_positive(builder, filter);
                builder.push("))");
            }
            None => {
                builder.push("NOT (");
                push_positive(builder, filter);
                builder.push(")");
            }
        }
    } else {
        push_positive(builder, filter);
    }
}

fn push_positive(builder: &mut QueryBuilder<Sqlite>, filter: &MediaFilter) {
    match filter.field {
        FilterField::Type => {
            let FilterOp::Eq(FilterValue::Types(types)) = &filter.op else {
                unreachable!("type filters are parsed as equality");
            };
            builder.push("media.\"type\" IN (");
            for (index, media_type) in types.iter().enumerate() {
                if index > 0 {
                    builder.push(", ");
                }
                builder.push_bind(media_type_db(*media_type));
            }
            builder.push(")");
        }
        FilterField::Ext => {
            let FilterOp::Eq(FilterValue::Exts(exts)) = &filter.op else {
                unreachable!("extension filters are parsed as equality");
            };
            builder.push("(");
            for (index, ext) in exts.iter().enumerate() {
                if index > 0 {
                    builder.push(" OR ");
                }
                builder.push("lower(media.name) LIKE ");
                builder.push_bind(format!("%.{ext}"));
            }
            builder.push(")");
        }
        FilterField::Hash => {
            let FilterOp::Eq(FilterValue::Hashes(hashes)) = &filter.op else {
                unreachable!("hash filters are parsed as equality");
            };
            builder.push("media.hash IN (");
            for (index, hash) in hashes.iter().enumerate() {
                if index > 0 {
                    builder.push(", ");
                }
                builder.push_bind(hash);
            }
            builder.push(")");
        }
        FilterField::Rating if matches!(filter.op, FilterOp::Eq(FilterValue::RatingLevels(_))) => {
            let FilterOp::Eq(FilterValue::RatingLevels(levels)) = &filter.op else {
                unreachable!("rating lists are parsed as equality");
            };
            push_rating_levels(builder, levels);
        }
        FilterField::Date => push_date_op(builder, &filter.op),
        _ => push_number_op(builder, field_sql(filter.field), &filter.op),
    }
}

fn field_sql(field: FilterField) -> &'static str {
    match field {
        FilterField::Width => "media.width",
        FilterField::Height => "media.height",
        FilterField::Resolution => "MAX(media.width, media.height)",
        FilterField::ShortSide => "MIN(media.width, media.height)",
        FilterField::Pixels => "(media.width * media.height)",
        FilterField::Mpixels => "(media.width * media.height / 1000000.0)",
        FilterField::Size => "media.size",
        FilterField::Ratio => "ROUND(CAST(media.width AS REAL) / NULLIF(media.height, 0), 2)",
        FilterField::Duration => "media.duration_sec",
        FilterField::Framerate => "media.framerate",
        FilterField::Frames => "media.frame_count",
        FilterField::Bitrate => {
            "(CASE WHEN media.duration_sec > 0 THEN media.size * 8.0 / media.duration_sec END)"
        }
        FilterField::Rating => RATING_SQL,
        FilterField::Date | FilterField::Type | FilterField::Ext | FilterField::Hash => {
            unreachable!("handled separately")
        }
    }
}

fn null_expression(field: FilterField) -> Option<&'static str> {
    match field {
        FilterField::Date => Some("media.date IS NULL"),
        FilterField::Duration => Some("media.duration_sec IS NULL"),
        FilterField::Framerate => Some("media.framerate IS NULL"),
        FilterField::Frames => Some("media.frame_count IS NULL"),
        FilterField::Rating => Some("(media.rating_level IS NULL AND (SELECT album.rating_level FROM albums album WHERE album.id = media.album_id) IS NULL)"),
        FilterField::Ratio => Some("media.height = 0"),
        FilterField::Bitrate => Some("(media.duration_sec IS NULL OR media.duration_sec <= 0)"),
        _ => None,
    }
}

fn push_rating_levels(builder: &mut QueryBuilder<Sqlite>, levels: &[Option<i64>]) {
    let has_unrated = levels.iter().any(Option::is_none);
    let rated: Vec<i64> = levels.iter().filter_map(|level| *level).collect();
    builder.push("(");
    if !rated.is_empty() {
        builder.push(RATING_SQL).push(" IN (");
        for (index, level) in rated.iter().enumerate() {
            if index > 0 {
                builder.push(", ");
            }
            builder.push_bind(*level);
        }
        builder.push(")");
    }
    if has_unrated {
        if !rated.is_empty() {
            builder.push(" OR ");
        }
        builder.push(RATING_SQL).push(" IS NULL");
    }
    builder.push(")");
}

fn push_rating_levels_negated(builder: &mut QueryBuilder<Sqlite>, levels: &[Option<i64>]) {
    let has_unrated = levels.iter().any(Option::is_none);
    let rated: Vec<i64> = levels.iter().filter_map(|level| *level).collect();
    builder.push("(");
    if has_unrated {
        // `-rating:30/none` excludes both the listed levels and unrated rows.
        builder.push(RATING_SQL).push(" IS NOT NULL");
        if !rated.is_empty() {
            builder.push(" AND ").push(RATING_SQL).push(" NOT IN (");
            for (index, level) in rated.iter().enumerate() {
                if index > 0 {
                    builder.push(", ");
                }
                builder.push_bind(*level);
            }
            builder.push(")");
        }
    } else {
        // Negating a rated level keeps unrated rows unless `none` is listed.
        builder.push(RATING_SQL).push(" IS NULL OR ").push(RATING_SQL).push(" NOT IN (");
        for (index, level) in rated.iter().enumerate() {
            if index > 0 {
                builder.push(", ");
            }
            builder.push_bind(*level);
        }
        builder.push(")");
    }
    builder.push(")");
}

fn push_number_op(builder: &mut QueryBuilder<Sqlite>, expression: &str, op: &FilterOp) {
    match op {
        FilterOp::Eq(value) => {
            builder.push(expression).push(" = ");
            push_bind_value(builder, value);
        }
        FilterOp::Lt(value) => {
            builder.push(expression).push(" < ");
            push_bind_value(builder, value);
        }
        FilterOp::Le(value) => {
            builder.push(expression).push(" <= ");
            push_bind_value(builder, value);
        }
        FilterOp::Gt(value) => {
            builder.push(expression).push(" > ");
            push_bind_value(builder, value);
        }
        FilterOp::Ge(value) => {
            builder.push(expression).push(" >= ");
            push_bind_value(builder, value);
        }
        FilterOp::Range {
            lo,
            hi,
            exclusive_hi,
        } => {
            let mut has_bound = false;
            if let Some(lo) = lo {
                builder.push(expression).push(" >= ");
                push_bind_value(builder, lo);
                has_bound = true;
            }
            if let Some(hi) = hi {
                if has_bound {
                    builder.push(" AND ");
                }
                builder.push(expression);
                builder.push(if *exclusive_hi { " < " } else { " <= " });
                push_bind_value(builder, hi);
            }
        }
        FilterOp::Approx { value, percent } => {
            let offset = value * percent / 100.0;
            builder
                .push(expression)
                .push(" BETWEEN ")
                .push_bind(value - offset)
                .push(" AND ")
                .push_bind(value + offset);
        }
    }
}

fn push_date_op(builder: &mut QueryBuilder<Sqlite>, op: &FilterOp) {
    match op {
        FilterOp::Eq(value) => {
            let FilterValue::Date(bound) = value else {
                unreachable!("date filters carry dates");
            };
            if bound.whole_day {
                builder
                    .push("media.date >= ")
                    .push_bind(bound.instant)
                    .push(" AND media.date < ")
                    .push_bind(bound.end());
            } else {
                builder.push("media.date = ").push_bind(bound.instant);
            }
        }
        FilterOp::Lt(value) => {
            let FilterValue::Date(bound) = value else {
                unreachable!("date filters carry dates");
            };
            builder.push("media.date < ").push_bind(bound.instant);
        }
        FilterOp::Le(value) => {
            let FilterValue::Date(bound) = value else {
                unreachable!("date filters carry dates");
            };
            if bound.whole_day {
                builder.push("media.date < ").push_bind(bound.end());
            } else {
                builder.push("media.date <= ").push_bind(bound.instant);
            }
        }
        FilterOp::Gt(value) => {
            let FilterValue::Date(bound) = value else {
                unreachable!("date filters carry dates");
            };
            if bound.whole_day {
                builder.push("media.date >= ").push_bind(bound.end());
            } else {
                builder.push("media.date > ").push_bind(bound.instant);
            }
        }
        FilterOp::Ge(value) => {
            let FilterValue::Date(bound) = value else {
                unreachable!("date filters carry dates");
            };
            builder.push("media.date >= ").push_bind(bound.instant);
        }
        FilterOp::Range {
            lo,
            hi,
            exclusive_hi,
        } => {
            let mut has_bound = false;
            if let Some(lo) = lo {
                let FilterValue::Date(bound) = lo else {
                    unreachable!("date filters carry dates");
                };
                builder.push("media.date >= ").push_bind(bound.instant);
                has_bound = true;
            }
            if let Some(hi) = hi {
                let FilterValue::Date(bound) = hi else {
                    unreachable!("date filters carry dates");
                };
                if has_bound {
                    builder.push(" AND ");
                }
                builder.push("media.date");
                if *exclusive_hi {
                    builder.push(" < ").push_bind(bound.instant);
                } else if bound.whole_day {
                    builder.push(" < ").push_bind(bound.end());
                } else {
                    builder.push(" <= ").push_bind(bound.instant);
                }
            }
        }
        FilterOp::Approx { .. } => {
            unreachable!("`~` is rejected for dates");
        }
    }
}

fn push_bind_value(builder: &mut QueryBuilder<Sqlite>, value: &FilterValue) {
    match value {
        FilterValue::Int(value) => {
            builder.push_bind(*value);
        }
        FilterValue::Float(value) => {
            builder.push_bind(*value);
        }
        FilterValue::Date(value) => {
            builder.push_bind(value.instant);
        }
        FilterValue::Types(_)
        | FilterValue::Exts(_)
        | FilterValue::Hashes(_)
        | FilterValue::RatingLevels(_) => {
            unreachable!("list values are not numeric")
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn one(raw: &str) -> MediaFilter {
        let mut filters = parse_filters(Some(raw)).expect("filter parses");
        assert_eq!(filters.len(), 1);
        filters.remove(0)
    }

    #[test]
    fn parses_size_ranges_with_binary_units() {
        let filter = one("size:<=1M");
        assert_eq!(filter.field, FilterField::Size);
        assert!(!filter.negated);
        match filter.op {
            FilterOp::Le(FilterValue::Int(value)) => assert_eq!(value, 1024 * 1024),
            other => panic!("unexpected op: {other:?}"),
        }

        let filter = one("size:200kb..1.5M");
        match filter.op {
            FilterOp::Range {
                lo,
                hi,
                exclusive_hi,
            } => {
                assert!(!exclusive_hi);
                assert!(matches!(lo, Some(FilterValue::Int(204_800))));
                assert!(matches!(hi, Some(FilterValue::Int(1_572_864))));
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn parses_counts_with_decimal_units() {
        let filter = one("pixels:>5M");
        match filter.op {
            FilterOp::Gt(FilterValue::Int(value)) => assert_eq!(value, 5_000_000),
            other => panic!("unexpected op: {other:?}"),
        }

        let filter = one("frames:1.5K");
        match filter.op {
            FilterOp::Eq(FilterValue::Int(value)) => assert_eq!(value, 1_500),
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn parses_ratio_and_rounds_to_two_decimals() {
        let filter = one("ratio:>=16:9");
        match filter.op {
            FilterOp::Ge(FilterValue::Float(value)) => {
                assert!((value - 1.78).abs() < f64::EPSILON);
            }
            other => panic!("unexpected op: {other:?}"),
        }

        let filter = one("ratio:16/9..21/9");
        match filter.op {
            FilterOp::Range { lo, hi, .. } => {
                assert!(
                    matches!(lo, Some(FilterValue::Float(value)) if (value - 1.78).abs() < f64::EPSILON)
                );
                assert!(
                    matches!(hi, Some(FilterValue::Float(value)) if (value - 2.33).abs() < f64::EPSILON)
                );
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn parses_dates_as_whole_utc_days() {
        let filter = one("-date:2024-01-01..2024-12-31");
        assert!(filter.negated);
        match filter.op {
            FilterOp::Range {
                lo: Some(FilterValue::Date(lo)),
                hi: Some(FilterValue::Date(hi)),
                ..
            } => {
                assert!(lo.whole_day);
                assert!(hi.whole_day);
                assert_eq!(
                    lo.instant,
                    Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap()
                );
                assert_eq!(hi.end(), Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap());
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn parses_duration_units_and_timecodes() {
        for (raw, expected) in [
            ("duration:90", 90.0),
            ("duration:90s", 90.0),
            ("duration:1m30s", 90.0),
            ("duration:2h", 7200.0),
            ("duration:1:30", 90.0),
            ("duration:1:02:03", 3723.0),
        ] {
            match one(raw).op {
                FilterOp::Eq(FilterValue::Float(value)) => {
                    assert!((value - expected).abs() < f64::EPSILON, "{raw}");
                }
                other => panic!("unexpected op for {raw}: {other:?}"),
            }
        }
    }

    #[test]
    fn parses_approximate_values() {
        let filter = one("duration:30~5%");
        match filter.op {
            FilterOp::Approx { value, percent } => {
                assert!((value - 30.0).abs() < f64::EPSILON);
                assert!((percent - 5.0).abs() < f64::EPSILON);
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn parses_type_and_extension_lists() {
        match one("type:img/vid").op {
            FilterOp::Eq(FilterValue::Types(types)) => {
                assert_eq!(types, vec![MediaType::Image, MediaType::Video]);
            }
            other => panic!("unexpected op: {other:?}"),
        }

        match one("ext:.JPG/png").op {
            FilterOp::Eq(FilterValue::Exts(exts)) => assert_eq!(exts, vec!["jpg", "png"]),
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn swaps_reversed_ranges() {
        match one("width:20..10").op {
            FilterOp::Range { lo, hi, .. } => {
                assert!(matches!(lo, Some(FilterValue::Int(10))));
                assert!(matches!(hi, Some(FilterValue::Int(20))));
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn rejects_invalid_filters() {
        for raw in [
            "bogus:1",
            "width:..",
            "pixels:1.5",
            "date:2024-13-01",
            "ratio:1:0",
            "size:1T",
            "duration:1x",
            "ext:jp g",
            "width:>=",
            "date:2024-01-01~5%",
        ] {
            assert!(parse_filters(Some(raw)).is_err(), "{raw} should fail");
        }
    }
}
