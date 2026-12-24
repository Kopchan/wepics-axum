use std::fs;

use anyhow::{Context, Result};

use crate::config::{LauncherConfig, Layout};
use crate::configure::{self, ConfigureOverrides};
use crate::engine;
use crate::platform;
use crate::tui;

pub fn run(cfg: &mut LauncherConfig) -> Result<()> {
    if !crate::ui::interactive() {
        anyhow::bail!("`wepics setup` is interactive; run it from a terminal");
    }
    tui::intro("Wepics Setup", env!("CARGO_PKG_VERSION"));
    let result = run_inner(cfg);
    match result {
        Ok(true) => Ok(()),
        Ok(false) => {
            tui::outro();
            Ok(())
        }
        Err(err) if tui::is_cancelled(&err) => {
            tui::outro();
            Ok(())
        }
        Err(err) => {
            tui::outro();
            Err(err)
        }
    }
}

fn run_inner(cfg: &mut LauncherConfig) -> Result<bool> {
    let layout = Layout::new(cfg);
    tui::stage(
        1,
        2,
        "Installation setup",
        &[
            "current installation is kept; only server configuration changes.",
            &format!("directory: {}", tui::display_path(&layout.install_dir)),
        ],
    );
    engine::print_status(cfg, &layout);
    println!();
    if !tui::confirm("Continue with setup?", false)? {
        tui::error("Cancelled. Nothing was changed.");
        return Ok(false);
    }

    let scope = configure::detect_scope(cfg);
    // Server configuration phase: the exact same stages as in `wepics-get`.
    let answers = configure::prompt(cfg, scope, &ConfigureOverrides::default())?;
    let launcher = layout.launcher_binary();
    let started = configure::apply(cfg, scope, &answers, &launcher, &layout.install_dir)?;
    if !started {
        println!();
        tui::note("Open a new terminal for PATH changes to take effect.");
    }
    Ok(started)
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
media = {media}
cache = {cache}
site = {site}
site_override = {site_override}
certificate = {certificate}
logs = {logs}
runtime = {runtime}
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
        media = toml_quote(&layout.media_dir.to_string_lossy()),
        cache = toml_quote(&layout.cache_dir.to_string_lossy()),
        site = toml_quote(&layout.site_dir.to_string_lossy()),
        site_override = toml_quote(&layout.site_override_dir.to_string_lossy()),
        certificate = toml_quote(&layout.certificate_dir.to_string_lossy()),
        logs = toml_quote(&layout.logs_dir.to_string_lossy()),
        runtime = toml_quote(&layout.runtime_dir.to_string_lossy()),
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
    println!("  file:    {}", tui::display_path(&layout.config_path));
    println!("  engine:  {}", cfg.engine.mode);
    println!("  config:");
    for line in cfg.to_toml()?.lines() {
        println!("    {line}");
    }

    println!();
    println!("Resolved paths (native)");
    println!("  install:  {}", tui::display_path(&layout.install_dir));
    println!("  server:   {}", tui::display_path(&layout.server_binary));
    println!("  data:     {}", tui::display_path(&layout.data_dir));
    println!("  media:    {}", tui::display_path(&layout.media_dir));
    println!("  database: {}", tui::display_path(&layout.database_path));
    println!("  site:     {}", tui::display_path(&layout.site_dir));
    println!(
        "  override: {}",
        tui::display_path(&layout.site_override_dir)
    );
    println!("  cache:    {}", tui::display_path(&layout.cache_dir));
    println!("  logs:     {}", tui::display_path(&layout.logs_dir));
    println!("  runtime:  {}", tui::display_path(&layout.runtime_dir));
    println!("  tools:    {}", tui::display_path(&layout.tools_dir));
    println!("  config:   {}", tui::display_path(&layout.server_config()));

    println!();
    println!("Resolved paths (docker)");
    println!("  compose: {}", tui::display_path(&layout.compose_file));
    println!("  image:   {}", cfg.docker.image);
    println!("  data:    volume {}", cfg.docker.data_volume);
    println!(
        "  media:   {}",
        tui::display_path(&layout.docker_media_dir())
    );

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
    println!("Server defaults (override in server.toml or with flags)");
    println!("  serve.host            0.0.0.0");
    println!("  serve.http_port       {}", cfg.server.http_port);
    println!("  serve.https_port      {}", cfg.server.https_port);
    println!("  serve.bind_attempts   100");
    println!(
        "  path.data             {}",
        tui::display_path(&layout.data_dir)
    );
    println!(
        "  path.media            {}",
        tui::display_path(&layout.media_dir)
    );
    println!(
        "  path.database         {}",
        tui::display_path(&layout.database_path)
    );
    println!(
        "  path.site             {}",
        tui::display_path(&layout.site_dir)
    );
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
