mod cli;
mod config;
mod engine;
mod install;
mod menu;
mod platform;
mod setup;
mod tray;
mod ui;

use std::fs::OpenOptions;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use clap::Parser;

use crate::cli::{Cli, Command as CliCommand};
use crate::config::{LauncherConfig, Layout};
use crate::install::InstallOptions;

fn main() {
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
            },
        ),
        CliCommand::Start { tray } => {
            let layout = Layout::new(&cfg);
            engine::start(&cfg, &layout)?;
            if tray {
                return tray::run(cfg);
            }
            Ok(())
        }
        CliCommand::Stop => {
            let layout = Layout::new(&cfg);
            engine::stop(&cfg, &layout)
        }
        CliCommand::Restart { tray } => {
            let layout = Layout::new(&cfg);
            engine::restart(&cfg, &layout)?;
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
    let has_path_data = args
        .iter()
        .any(|arg| arg == "--path-data" || arg.starts_with("--path-data="))
        || std::env::var_os("PATH_DATA").is_some();
    if (admin_create || regular) && !has_path_data {
        command.arg("--path-data").arg(&layout.data_dir);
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
    // GUI builds have no stderr, so keep a small log next to the launcher config.
    let path = config::home_dir().join("launcher-error.log");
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
