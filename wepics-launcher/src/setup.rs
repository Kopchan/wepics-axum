use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::config::{EngineMode, LauncherConfig, Layout, MediaLocation, internal_media_dir};
use crate::engine;
use crate::platform;
use crate::storage;
use crate::ui;

pub fn run(cfg: &mut LauncherConfig) -> Result<()> {
    if !ui::interactive() {
        anyhow::bail!("`wepics setup` is interactive; run it from a terminal");
    }
    let layout = Layout::new(cfg);
    println!("Wepics setup");
    println!("  launcher: {}", layout.launcher_binary().display());
    println!("  config:   {}", layout.config_path.display());
    println!();
    engine::print_status(cfg, &layout);
    println!();
    println!("This can change your user PATH, login startup and server configuration.");
    if !ui::confirm("Continue with setup?", false) {
        println!("Cancelled. Nothing was changed.");
        return Ok(());
    }
    println!();

    setup_path(&layout)?;
    println!();
    setup_startup(cfg, &layout)?;
    println!();
    setup_storage(cfg, &layout)?;
    let layout = Layout::new(cfg);
    println!();
    setup_server_config(cfg, &layout)?;
    println!();

    let saved = cfg.save()?;
    println!("Saved {}", saved.display());
    if ui::confirm("Start Wepics Server now?", true) {
        engine::start(cfg, &layout)?;
    }

    println!();
    println!("Open a new terminal for PATH changes to take effect.");
    Ok(())
}

fn setup_path(layout: &Layout) -> Result<()> {
    let Some(bin_dir) = layout.launcher_binary().parent().map(Path::to_path_buf) else {
        return Ok(());
    };

    if platform::path_contains(&bin_dir) {
        println!("[PATH] {} is already on PATH", bin_dir.display());
        return Ok(());
    }

    println!("[PATH] Add {} to your user PATH?", bin_dir.display());
    if ui::confirm("Add it now?", true) {
        platform::add_to_path(&bin_dir)?;
        println!("       Added. New terminals can run `wepics` directly.");
    } else {
        println!("       Skipped.");
    }
    Ok(())
}

fn setup_startup(cfg: &mut LauncherConfig, layout: &Layout) -> Result<()> {
    println!("[Startup] Login autostart");
    let currently = platform::autostart_enabled();
    if currently {
        println!("          A startup entry already exists.");
    }

    let enable = ui::confirm("Start Wepics Server when you log in?", true);
    cfg.startup.enabled = enable;
    if !enable {
        platform::disable_autostart()?;
        println!("          Startup entry removed.");
        return Ok(());
    }

    let default_engine = if cfg.startup.engine == EngineMode::Native {
        0
    } else {
        1
    };
    let choice = ui::choose(
        "Which engine should autostart use?",
        &["native", "docker"],
        default_engine,
    );
    let selected = if choice == 0 {
        EngineMode::Native
    } else {
        EngineMode::Docker
    };
    cfg.startup.engine = selected;
    cfg.engine.mode = selected;

    let with_tray = ui::confirm("Show the tray icon after login?", true);
    cfg.startup.with_tray = with_tray;

    platform::enable_autostart(&layout.launcher_binary(), with_tray)?;
    println!(
        "          Installed: {}",
        platform::autostart_command(&layout.launcher_binary(), with_tray)
    );

    #[cfg(all(unix, not(target_os = "macos")))]
    if with_tray {
        println!(
            "          note: GNOME needs an AppIndicator extension; without it the server still runs."
        );
    }
    Ok(())
}

fn setup_storage(cfg: &mut LauncherConfig, layout: &Layout) -> Result<()> {
    println!("[Storage] Media and database");
    println!("          media:    {}", layout.media_dir.display());
    println!("          database: {}", layout.database_path.display());
    if !ui::confirm("Change where media or the database is stored?", false) {
        return Ok(());
    }
    let (media, media_dir) = storage::prompt_media(cfg, layout)?;
    let target_media = match (&media, &media_dir) {
        (MediaLocation::External, Some(dir)) => {
            let expanded = storage::expand_user_path(&dir.to_string_lossy());
            if expanded.is_absolute() {
                expanded
            } else {
                layout.install_dir.join(expanded)
            }
        }
        _ => {
            if cfg.storage.media == MediaLocation::Internal {
                layout.media_dir.clone()
            } else {
                internal_media_dir(cfg)
            }
        }
    };
    let database = storage::prompt_database(layout, &target_media, cfg.storage.database);
    let paths = storage::apply(cfg, media, media_dir, database)?;
    println!("          media:    {}", paths.media.display());
    println!("          database: {}", paths.database.display());
    println!("          Restart the server to apply the new locations.");
    Ok(())
}

fn setup_server_config(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    println!("[Server] Configuration");
    println!("         file:     {}", layout.server_config().display());
    println!("         http:     {}", cfg.server.http_port);
    println!("         https:    {}", cfg.server.https_port);
    println!("         data:     {}", layout.data_dir.display());
    println!("         media:    {}", layout.media_dir.display());
    println!("         database: {}", layout.database_path.display());

    if layout.server_config().is_file() {
        println!("         The server configuration already exists; leaving it untouched.");
        return Ok(());
    }

    if ui::confirm("Write a documented server config.toml now?", true) {
        write_server_config(cfg, layout)?;
        println!("         Created {}", layout.server_config().display());
    } else {
        println!("         It will be created automatically on the first server start.");
    }
    Ok(())
}

pub fn write_server_config(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    let path = layout.server_config();
    if path.is_file() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = format!(
        r#"# Wepics Server configuration.
# Priority: this file < environment < command line.
# Every key has the same name in all three layers, uppercased and joined by
# underscores for the environment, dashed for the command line:
#   serve.http_port -> SERVE_HTTP_PORT -> --serve-http-port

[serve]
host = "0.0.0.0"
http_port = {http}
https_port = {https}
bind_attempts = 100
# public_url = "https://gallery.example.com"

[path]
data = {data}
public = {public}
media = {media}
database = {database}

[auth]
# Open registration for ordinary users.
allow_signup = true
# Bearer token lifetime, in days.
token_days = 30
# Created on first start when the database has no administrator yet.
# bootstrap_admin_login = "admin"
# bootstrap_admin_password = "change-me"
# bootstrap_admin_nickname = "Admin"

[preview.transcode]
enabled = true
time = 10
"#,
        http = cfg.server.http_port,
        https = cfg.server.https_port,
        data = toml_quote(&layout.data_dir.to_string_lossy()),
        public = toml_quote(&layout.public_dir.to_string_lossy()),
        media = toml_quote(&layout.media_dir.to_string_lossy()),
        database = toml_quote(&layout.database_path.to_string_lossy()),
    );
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))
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

pub fn print_config(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    println!("Launcher configuration");
    println!("  file:    {}", layout.config_path.display());
    println!("  engine:  {}", cfg.engine.mode);
    println!("  config:");
    for line in cfg.to_toml()?.lines() {
        println!("    {line}");
    }

    println!();
    println!("Resolved paths (native)");
    println!("  install:  {}", layout.install_dir.display());
    println!("  server:   {}", layout.server_binary.display());
    println!("  data:     {}", layout.data_dir.display());
    println!("  media:    {}", layout.media_dir.display());
    println!("  database: {}", layout.database_path.display());
    println!("  public:   {}", layout.public_dir.display());
    println!("  tools:   {}", layout.tools_dir.display());
    println!("  config:  {}", layout.server_config().display());

    println!();
    println!("Resolved paths (docker)");
    println!("  compose: {}", layout.compose_file.display());
    println!("  image:   {}", cfg.docker.image);
    println!("  data:    volume {}", cfg.docker.data_volume);
    println!("  media:   {}", layout.docker_media_dir().display());

    println!();
    println!("Startup");
    println!("  enabled:  {}", cfg.startup.enabled);
    println!(
        "  with tray:{}",
        if cfg.startup.with_tray { " yes" } else { " no" }
    );
    println!(
        "  entry:    {}",
        platform::autostart_description().unwrap_or_else(|| "not installed".to_string())
    );

    println!();
    println!("Server defaults (override in config.toml or with flags)");
    println!("  serve.host            0.0.0.0");
    println!("  serve.http_port       {}", cfg.server.http_port);
    println!("  serve.https_port      {}", cfg.server.https_port);
    println!("  serve.bind_attempts   100");
    println!("  path.data             {}", layout.data_dir.display());
    println!("  path.media            {}", layout.media_dir.display());
    println!("  path.database         {}", layout.database_path.display());
    println!("  path.public           {}", layout.public_dir.display());
    println!("  auth.allow_signup     true");
    println!("  auth.token_days       30");
    println!("  preview.transcode     10 seconds");
    Ok(())
}

pub fn edit_config(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    if !layout.config_path.is_file() {
        cfg.save()?;
    }
    platform::open_path(&layout.config_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_server_config_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        let layout = Layout::new(&cfg);
        write_server_config(&cfg, &layout).unwrap();
        let path = layout.server_config();
        assert!(path.is_file());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("[serve]"));
        assert!(text.contains("http_port = 33680"));

        fs::write(&path, "sentinel").unwrap();
        write_server_config(&cfg, &layout).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "sentinel");
    }
}
