#[derive(Clone, Copy)]
pub(crate) struct SortOption {
    pub(crate) label: &'static str,
    pub(crate) key: &'static str,
    /// Direction used when the field is first chosen, matching Vue's `reverse` metadata.
    pub(crate) default_descending: bool,
}


pub(crate) const SORT_OPTIONS: &[SortOption] = &[
    SortOption { label: "Name", key: "name", default_descending: false },
    SortOption { label: "Date", key: "date", default_descending: true },
    SortOption { label: "Random", key: "random", default_descending: false },
    SortOption { label: "Size", key: "size", default_descending: true },
    SortOption { label: "Height", key: "height", default_descending: true },
    SortOption { label: "Width", key: "width", default_descending: true },
    SortOption { label: "Ratio", key: "ratio", default_descending: true },
    SortOption { label: "Squareness", key: "square", default_descending: false },
    SortOption { label: "Reacts", key: "reacts", default_descending: true },
    SortOption { label: "Duration", key: "duration", default_descending: true },
    SortOption { label: "Bitrate", key: "bitrate", default_descending: true },
    SortOption { label: "Framerate", key: "framerate", default_descending: true },
];


pub(crate) fn parse_sort_session(raw: &str) -> (usize, bool, Option<i64>) {
    let raw = raw.trim();
    let (descending, rest) = match raw.strip_prefix('-') {
        Some(rest) if !rest.is_empty() => (true, rest),
        _ => (false, raw),
    };
    let (name, special) = match rest.split_once(':') {
        Some((name, special)) => (name, Some(special)),
        None => (rest, None),
    };
    let index = SORT_OPTIONS
        .iter()
        .position(|option| option.key.eq_ignore_ascii_case(name.trim()))
        .unwrap_or(1);
    let option = &SORT_OPTIONS[index];
    if option.key == "random" {
        let seed = special.and_then(|value| value.trim().parse::<i64>().ok());
        (index, false, seed)
    } else {
        (index, descending, None)
    }
}


pub(crate) fn sort_query_string(index: usize, descending: bool, seed: Option<i64>) -> String {
    let option = &SORT_OPTIONS[index.min(SORT_OPTIONS.len() - 1)];
    if option.key == "random" {
        format!("random:{}", seed.unwrap_or(1))
    } else if descending {
        format!("-{}", option.key)
    } else {
        option.key.to_string()
    }
}

pub(crate) fn new_random_seed() -> i64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    100_000 + (nanos % 900_000) as i64
}
