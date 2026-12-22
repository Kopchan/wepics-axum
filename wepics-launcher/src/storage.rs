use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::config::{
    DatabaseLocation, LauncherConfig, Layout, MediaLocation, database_path_for, internal_media_dir,
};
use crate::ui;

#[derive(Clone, Debug)]
pub struct StoragePaths {
    pub media: PathBuf,
    pub database: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExplicitPaths {
    pub media: bool,
    pub database: bool,
}

/// Platform default for the user's media folder used by the installer wizard.
pub fn user_home() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(value) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(value);
        }
    }
    if let Some(value) = std::env::var_os("HOME") {
        return PathBuf::from(value);
    }
    PathBuf::from(".")
}

/// Default external library folder: `~/Pictures/Wepics` (on Linux the XDG
/// Pictures directory is used when it is configured).
pub fn default_external_media_dir() -> PathBuf {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = user_home();
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        if let Ok(text) = fs::read_to_string(config_home.join("user-dirs.dirs")) {
            let home_text = home.to_string_lossy();
            for line in text.lines() {
                let line = line.trim();
                let Some(rest) = line.strip_prefix("XDG_PICTURES_DIR=") else {
                    continue;
                };
                let value = rest.trim().trim_matches('"');
                if value.is_empty() {
                    continue;
                }
                let expanded = value.replace("$HOME", &home_text);
                let path = PathBuf::from(expanded);
                if path.is_absolute() {
                    return path.join("Wepics");
                }
            }
        }
        home.join("Pictures").join("Wepics")
    }

    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        user_home().join("Pictures").join("Wepics")
    }
}

/// Expands a leading `~` in a user supplied path.
pub fn expand_user_path(value: &str) -> PathBuf {
    let trimmed = value.trim();
    if trimmed == "~" {
        return user_home();
    }
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        return user_home().join(rest);
    }
    PathBuf::from(trimmed)
}

/// Read which path keys are explicitly present in the server `config.toml`.
pub fn explicit_server_paths(layout: &Layout) -> ExplicitPaths {
    let path = layout.server_config();
    let Ok(text) = fs::read_to_string(path) else {
        return ExplicitPaths::default();
    };
    let Ok(value) = toml::from_str::<toml::Table>(&text) else {
        return ExplicitPaths::default();
    };
    let path = value.get("path").and_then(toml::Value::as_table);
    let non_empty = |key: &str| {
        path.and_then(|table| table.get(key))
            .and_then(toml::Value::as_str)
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
    };
    ExplicitPaths {
        media: non_empty("media"),
        database: non_empty("database") || non_empty("database_url"),
    }
}

/// Updates the in-memory launcher config for a storage choice and returns the
/// resulting layout, without creating any files or folders.
pub fn select(
    cfg: &mut LauncherConfig,
    media: MediaLocation,
    media_dir: Option<PathBuf>,
    database: DatabaseLocation,
) -> Result<Layout> {
    let before = Layout::new(cfg);
    let install_dir = before.install_dir.clone();

    let chosen_media = match media {
        MediaLocation::Internal => {
            if cfg.storage.media == MediaLocation::External {
                if cfg.native.data == Path::new("data") {
                    PathBuf::from("media")
                } else {
                    internal_media_dir(cfg)
                }
            } else {
                cfg.native.media.clone()
            }
        }
        MediaLocation::External => {
            let raw = media_dir
                .ok_or_else(|| anyhow::anyhow!("a media folder is required for external media"))?;
            let expanded = expand_user_path(&raw.to_string_lossy());
            if expanded.as_os_str().is_empty() {
                bail!("the media folder is empty");
            }
            if expanded.is_absolute() {
                expanded
            } else {
                install_dir.join(expanded)
            }
        }
    };

    cfg.native.media = chosen_media.clone();
    cfg.docker.media = chosen_media;
    cfg.storage.media = media;
    cfg.storage.database = database;
    Ok(Layout::new(cfg))
}

/// Applies a storage choice: updates `launcher.toml`, writes the selected paths
/// to the server `config.toml`, creates the folders and refreshes an existing
/// Docker compose file.
pub fn apply(
    cfg: &mut LauncherConfig,
    media: MediaLocation,
    media_dir: Option<PathBuf>,
    database: DatabaseLocation,
) -> Result<StoragePaths> {
    let layout = select(cfg, media, media_dir, database)?;
    fs::create_dir_all(&layout.media_dir)
        .with_context(|| format!("cannot create {}", layout.media_dir.display()))?;
    if let Some(parent) = layout.database_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }

    cfg.save_to(&layout.config_path)?;
    write_server_storage(cfg, &layout)?;
    if layout.compose_file.is_file() {
        crate::engine::write_compose(cfg, &layout)?;
    }

    Ok(StoragePaths {
        media: layout.media_dir,
        database: layout.database_path,
    })
}

/// Writes `path.media` and `path.database` into the server config, creating it
/// with the documented defaults when it does not exist yet.
pub fn write_server_storage(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    let path = layout.server_config();
    if path.is_file() {
        let text =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let updated = set_toml_path_keys(&text, &layout.media_dir, &layout.database_path);
        if updated != text {
            fs::write(&path, updated)
                .with_context(|| format!("cannot write {}", path.display()))?;
        }
    } else {
        crate::setup::write_server_config(cfg, layout)?;
    }
    Ok(())
}

/// Prompt for the media location. All paths are computed without touching the
/// filesystem, so the installer can ask before creating anything.
pub fn prompt_media(
    cfg: &LauncherConfig,
    layout: &Layout,
) -> Result<(MediaLocation, Option<PathBuf>)> {
    let internal = if cfg.storage.media == MediaLocation::Internal {
        layout.media_dir.clone()
    } else {
        internal_media_dir(cfg)
    };
    let external = if cfg.storage.media == MediaLocation::External {
        layout.media_dir.clone()
    } else {
        default_external_media_dir()
    };
    let options = [
        format!("Internal ({})", internal.display()),
        format!("External folder ({})", external.display()),
    ];
    let options_ref: Vec<&str> = options.iter().map(String::as_str).collect();
    let default = if cfg.storage.media == MediaLocation::External {
        1
    } else {
        0
    };
    let choice = ui::choose(
        "Where should the media library live?",
        &options_ref,
        default,
    );
    if choice == 0 {
        return Ok((MediaLocation::Internal, None));
    }

    let raw = ui::ask("Media folder", &external.display().to_string());
    let path = expand_user_path(&raw);
    if path.as_os_str().is_empty() {
        bail!("the media folder is empty");
    }
    Ok((MediaLocation::External, Some(path)))
}

/// Prompt for the database location for a given media folder.
pub fn prompt_database(
    layout: &Layout,
    media_dir: &Path,
    current: DatabaseLocation,
) -> DatabaseLocation {
    let media = media_dir.to_path_buf();
    let internal = database_path_for(&layout.data_dir, &media, DatabaseLocation::Internal);
    let inside = database_path_for(&layout.data_dir, &media, DatabaseLocation::Inside);
    let beside = database_path_for(&layout.data_dir, &media, DatabaseLocation::Beside);
    let options = [
        format!("Internal ({})", internal.display()),
        format!("Inside the media folder ({})", inside.display()),
        format!("Beside the media folder ({})", beside.display()),
    ];
    let options_ref: Vec<&str> = options.iter().map(String::as_str).collect();
    let default = match current {
        DatabaseLocation::Internal => 0,
        DatabaseLocation::Inside => 1,
        DatabaseLocation::Beside => 2,
    };
    match ui::choose(
        "Where should the database (metadata) live?",
        &options_ref,
        default,
    ) {
        0 => DatabaseLocation::Internal,
        1 => DatabaseLocation::Inside,
        _ => DatabaseLocation::Beside,
    }
}

fn toml_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn key_line(line: &str, key: &str) -> bool {
    let trimmed = line.trim_start();
    let Some(rest) = trimmed.strip_prefix(key) else {
        return false;
    };
    rest.trim_start().starts_with('=')
}

fn section_header(line: &str) -> Option<&str> {
    let without_comment = line.split('#').next().unwrap_or("").trim();
    without_comment
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
}

/// Updates only `path.media` and `path.database`, preserving comments and all
/// other keys in an existing server config.
pub fn set_toml_path_keys(text: &str, media: &Path, database: &Path) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let had_trailing_newline = text.ends_with('\n');
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let media_line = format!("media = {}", toml_quote(&media.to_string_lossy()));
    let database_line = format!("database = {}", toml_quote(&database.to_string_lossy()));

    let path_section = lines
        .iter()
        .position(|line| section_header(line) == Some("path"));

    let Some(start) = path_section else {
        if !lines.is_empty()
            && !lines
                .last()
                .map(|line| line.trim().is_empty())
                .unwrap_or(false)
        {
            lines.push(String::new());
        }
        lines.push("[path]".to_string());
        lines.push(media_line);
        lines.push(database_line);
        let mut out = lines.join(newline);
        out.push_str(newline);
        return out;
    };

    let end = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, line)| section_header(line).is_some())
        .map(|(index, _)| index)
        .unwrap_or(lines.len());

    let indent_of = |line: &str| line[..line.len() - line.trim_start().len()].to_string();

    let media_index = lines
        .iter()
        .enumerate()
        .take(end)
        .skip(start + 1)
        .find(|(_, line)| key_line(line, "media"))
        .map(|(index, _)| index);
    match media_index {
        Some(index) => {
            lines[index] = format!("{}{}", indent_of(&lines[index]), media_line);
        }
        None => {
            lines.insert(end, media_line);
        }
    }

    // The section end and indexes may have shifted after inserting media.
    let end = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, line)| section_header(line).is_some())
        .map(|(index, _)| index)
        .unwrap_or(lines.len());
    let database_index = lines
        .iter()
        .enumerate()
        .take(end)
        .skip(start + 1)
        .find(|(_, line)| key_line(line, "database"))
        .map(|(index, _)| index);
    match database_index {
        Some(index) => {
            lines[index] = format!("{}{}", indent_of(&lines[index]), database_line);
        }
        None => {
            lines.insert(end, database_line);
        }
    }

    let mut out = lines.join(newline);
    if had_trailing_newline {
        out.push_str(newline);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_only_the_path_keys_and_keeps_comments() {
        let before = "# top\n[serve]\nhttp_port = 33680\n\n[path]\n# keep me\ndata = \"data\"\nmedia = \"old\"\ncache = \"cache\"\n\n[auth]\nallow_signup = true\n";
        let after = set_toml_path_keys(
            before,
            Path::new("/home/me/Pictures/Wepics"),
            Path::new("/home/me/Pictures/Wepics/.wepics/wepics.db"),
        );
        assert!(after.contains("# top"));
        assert!(after.contains("# keep me"));
        assert!(after.contains("data = \"data\""));
        assert!(after.contains("cache = \"cache\""));
        assert!(after.contains("media = \"/home/me/Pictures/Wepics\""));
        assert!(after.contains("database = \"/home/me/Pictures/Wepics/.wepics/wepics.db\""));
        assert!(after.contains("[auth]\nallow_signup = true"));
        assert!(!after.contains("\"old\""));
    }

    #[test]
    fn adds_a_path_section_and_missing_database() {
        let after = set_toml_path_keys(
            "[path]\nmedia = \"old\"\n",
            Path::new("/m"),
            Path::new("/d"),
        );
        assert!(after.contains("media = \"/m\""));
        assert!(after.contains("database = \"/d\""));
        let after =
            set_toml_path_keys("[serve]\nhttp_port = 1\n", Path::new("/m"), Path::new("/d"));
        assert!(after.contains("[path]"));
        assert!(after.contains("media = \"/m\""));
        assert!(after.contains("database = \"/d\""));
    }

    #[test]
    fn escapes_windows_backslashes() {
        let after = set_toml_path_keys(
            "[path]\nmedia = \"x\"\n",
            Path::new(r"C:\Media\Wepics"),
            Path::new(r"C:\Media\Wepics\.wepics\wepics.db"),
        );
        let parsed: toml::Table = toml::from_str(&after).unwrap();
        assert_eq!(parsed["path"]["media"].as_str(), Some(r"C:\Media\Wepics"));
        assert_eq!(
            parsed["path"]["database"].as_str(),
            Some(r"C:\Media\Wepics\.wepics\wepics.db")
        );
    }
}
