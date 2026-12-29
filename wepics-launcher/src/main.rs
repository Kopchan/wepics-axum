use std::fs::OpenOptions;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use clap::Parser;

use wepics_launcher::cert;
use wepics_launcher::cli::{Cli, Command as CliCommand};
use wepics_launcher::config::{self, LauncherConfig, Layout, MediaLocation};
use wepics_launcher::install::{self, InstallOptions};
use wepics_launcher::{engine, library, menu, platform, ports, setup, storage, tray, ui};

fn main() {
    wepics_launcher::tui::enable_ansi();
    let has_console = platform::prepare_process();
    if let Err(err) = run(has_console) {
        report_error(&err);
        std::process::exit(1);
    }
}

fn run(has_console: bool) -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = LauncherConfig::load()?;

    let Some(command) = cli.command else {
        return default_mode(&mut cfg, has_console);
    };

    match command {
        CliCommand::Setup => setup::run(&mut cfg),
        CliCommand::Install {
            engine,
            dir,
            version,
            force,
            no_start,
        } => install::run(
            &mut cfg,
            &InstallOptions {
                engine,
                dir,
                version,
                force,
                no_start,
                skip_confirm: false,
            },
        ),
        CliCommand::Start { tray, wait } => {
            let layout = Layout::new(&cfg);
            engine::start(&mut cfg, &layout)?;
            if tray {
                return tray::run(cfg);
            }
            if wait {
                return engine::wait_until_stopped(&cfg, &layout);
            }
            Ok(())
        }
        CliCommand::Stop => {
            let layout = Layout::new(&cfg);
            engine::stop(&cfg, &layout)
        }
        CliCommand::Restart { tray } => {
            let layout = Layout::new(&cfg);
            engine::restart(&mut cfg, &layout)?;
            if tray {
                return tray::run(cfg);
            }
            Ok(())
        }
        CliCommand::Status => {
            let layout = Layout::new(&cfg);
            engine::print_status(&cfg, &layout);
            Ok(())
        }
        CliCommand::Open => {
            let layout = Layout::new(&cfg);
            engine::open(&cfg, &layout)
        }
        CliCommand::Logs { follow } => {
            let layout = Layout::new(&cfg);
            engine::show_logs(&cfg, &layout, follow)
        }
        CliCommand::Config { write } => {
            let layout = Layout::new(&cfg);
            if write {
                setup::write_server_config(&cfg, &layout)?;
            }
            setup::print_config(&cfg, &layout)
        }
        CliCommand::Library => library::run(&mut cfg),
        CliCommand::Backup {
            server_config,
            database,
            fallback_database,
            output,
            label,
        } => {
            let layout = Layout::new(&cfg);
            let database = if let Some(database) = database {
                database
            } else if let Some(server_config) = server_config {
                wepics_launcher::backup::database_path_from_server_config(&server_config)
                    .or(fallback_database)
                    .unwrap_or_else(|| layout.database_path.clone())
            } else {
                wepics_launcher::backup::resolve_database_path(&layout)
            };
            match wepics_launcher::backup::backup_database_file(
                &database,
                output.as_deref(),
                label.as_deref(),
            )? {
                Some(path) => {
                    println!(
                        "Database backup: {}",
                        wepics_launcher::tui::display_path(&path)
                    );
                    Ok(())
                }
                None => {
                    println!(
                        "No database found at {}; nothing to back up.",
                        wepics_launcher::tui::display_path(&database)
                    );
                    Ok(())
                }
            }
        }
        CliCommand::Storage {
            media,
            media_dir,
            database,
            default_sources,
        } => {
            let media = media.unwrap_or(cfg.storage.media);
            let database = database.unwrap_or(cfg.storage.database);
            let media_dir = match (media, media_dir) {
                (MediaLocation::External, Some(dir)) => Some(dir),
                (MediaLocation::External, None) if cfg.storage.media == MediaLocation::External => {
                    Some(cfg.native.media.clone())
                }
                (MediaLocation::External, None) => {
                    bail!("--media-dir is required when --media external is selected")
                }
                (MediaLocation::Internal | MediaLocation::Library, _) => None,
            };
            let paths = storage::apply(&mut cfg, media, media_dir, database, default_sources)?;
            if media == MediaLocation::Library {
                println!("Media:    Virtual Library");
            } else {
                println!("Media:    {}", paths.media.display());
            }
            println!("Database: {}", paths.database.display());
            println!("Restart the server to apply the new locations.");
            Ok(())
        }
        CliCommand::Ports { http, https } => {
            let layout = Layout::new(&cfg);
            ports::write_ports(&mut cfg, &layout, http, https)?;
            println!("HTTP port:  {http}");
            println!("HTTPS port: {https}");
            Ok(())
        }
        CliCommand::Uninstall { purge, yes } => {
            let layout = Layout::new(&cfg);
            let prompt = if purge {
                format!(
                    "Uninstall Wepics Server and remove data in {}?",
                    wepics_launcher::tui::display_path(&layout.data_dir)
                )
            } else {
                format!(
                    "Uninstall Wepics Server from {}? Data and media are kept.",
                    wepics_launcher::tui::display_path(&layout.install_dir)
                )
            };
            if !yes && ui::interactive() && !ui::confirm(&prompt, false) {
                println!("Cancelled. Nothing was changed.");
                return Ok(());
            }
            install::uninstall(&cfg, &layout, purge)?;
            println!("Wepics Server was uninstalled.");
            Ok(())
        }
        CliCommand::TrustCert { system } => {
            let layout = Layout::new(&cfg);
            let cert = cert::trust_certificate(&layout, system)?;
            println!("Trusted {}", cert.display());
            Ok(())
        }
        CliCommand::Cli { args } => {
            let layout = Layout::new(&cfg);
            run_server_cli(&cfg, &layout, &args)
        }
        CliCommand::Tray { foreground } => {
            if foreground {
                tray::run(cfg)
            } else {
                tray::spawn_detached(&cfg)
            }
        }
        CliCommand::Menu => menu::run(&mut cfg),
    }
}

fn default_mode(cfg: &mut LauncherConfig, has_console: bool) -> Result<()> {
    if has_console && ui::interactive() {
        return menu::run(cfg);
    }

    match tray::run(cfg.clone()) {
        Ok(()) => Ok(()),
        Err(err) => {
            report_error(&err);
            // No console is attached and no tray host accepted the icon. The
            // server itself can still be managed from a terminal.
            Ok(())
        }
    }
}

fn run_server_cli(cfg: &LauncherConfig, layout: &Layout, args: &[String]) -> Result<()> {
    if cfg.engine.mode == config::EngineMode::Docker {
        if !layout.compose_file.is_file() {
            bail!("Wepics Server is not installed for Docker. Run `wepics install`.");
        }
        let mut command = Command::new("docker");
        command
            .args(["compose", "-f"])
            .arg(&layout.compose_file)
            .args([
                "-p",
                &cfg.docker.project,
                "run",
                "--rm",
                "--no-deps",
                "-T",
                "--entrypoint",
                "/app/wepics-server",
                "wepics",
            ]);
        if args.is_empty() {
            command.arg("--help");
        } else {
            command.args(args);
        }
        return status(command, "docker compose run");
    }

    if !layout.server_binary.is_file() {
        bail!(
            "Wepics Server is not installed at {}. Run `wepics install`.",
            layout.server_binary.display()
        );
    }

    let mut command = Command::new(&layout.server_binary);
    command.current_dir(&layout.install_dir);
    if args.is_empty() {
        command.arg("--help");
    } else {
        command.args(args);
    }

    let admin_create = args.first().map(String::as_str) == Some("admin")
        && args.get(1).map(String::as_str) == Some("create");
    let regular = args.first().map(String::as_str) != Some("admin");
    let has_path_config = args
        .iter()
        .any(|arg| arg == "--path-config" || arg.starts_with("--path-config="))
        || std::env::var_os("PATH_CONFIG").is_some();
    if (admin_create || regular) && !has_path_config {
        command.arg("--path-config").arg(layout.server_config());
    }
    let has_path_data = args
        .iter()
        .any(|arg| arg == "--path-data" || arg.starts_with("--path-data="))
        || std::env::var_os("PATH_DATA").is_some();
    if (admin_create || regular) && !has_path_data {
        command.arg("--path-data").arg(&layout.data_dir);
    }
    if admin_create
        && !args
            .iter()
            .any(|arg| arg == "--path-runtime" || arg.starts_with("--path-runtime="))
    {
        command.arg("--path-runtime").arg(&layout.runtime_dir);
    }

    status(command, "wepics-server")
}

fn status(mut command: Command, label: &str) -> Result<()> {
    let status = command
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("cannot run {label}"))?;
    if !status.success() {
        bail!("{label} exited with {status}");
    }
    Ok(())
}

fn report_error(err: &anyhow::Error) {
    // Keep a small log next to the launcher without creating an AppData tree on
    // every run; the file is only touched when an error actually happens.
    let path = config::error_log_path();
    let line = format!(
        "[{}] {err:#}\n",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_secs())
            .unwrap_or_default()
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }

    // A GUI build may not have a console, but writing to stderr is harmless.
    // Keeping it unconditional also makes piped CLI output usable.
    eprintln!("error: {err:#}");
}
