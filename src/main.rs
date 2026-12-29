use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use wepics_server::config::{self, AppConfig};
use wepics_server::layers;
use wepics_server::logging;
use wepics_server::routes;
use wepics_server::state::AppState;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // `wepics-server admin ...` is a one-shot command, not a server.
    if let Some(args) = wepics_server::auth::admin_subcommand() {
        if let Some(help) = wepics_server::auth::admin_help(&args) {
            print!("{help}");
            return Ok(());
        }
        if args.first().map(String::as_str) != Some("create") {
            eprintln!(
                "unknown admin command `{}`",
                args.first().map(String::as_str).unwrap_or("")
            );
            eprint!("{}", wepics_server::auth::ADMIN_USAGE);
            std::process::exit(2);
        }

        let cfg = Arc::new(AppConfig::load()?);
        // CLI commands do not start a server and must not write the server
        // startup marker into the log sinks.
        let result = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
            .block_on(async move {
                let state = AppState::connect(cfg).await?;
                wepics_server::auth::admin_create_command(&state, &args[1..]).await?;
                Ok::<(), Box<dyn std::error::Error>>(())
            });
        if let Err(err) = result {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // Build the config before the runtime exists so a bundled libvips can be
    // located through `VIPSHOME` while writing the environment is still
    // single-threaded. `AppConfig::load` merges server.toml, the environment
    // and the command line, in that order.
    let cfg = Arc::new(AppConfig::load()?);
    let _log_guards = logging::init(&cfg.log)?;
    config::vips::configure_prefix(cfg.tools.vips_home.as_deref());

    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run(cfg))
}

async fn run(cfg: Arc<AppConfig>) -> Result<(), Box<dyn std::error::Error>> {
    let modes = cfg.serve.modes;
    if !modes.rest && !modes.ipc {
        return Err("serve.modes must include rest and/or ipc".into());
    }
    let state = AppState::connect(cfg.clone()).await?;
    let tool_support = config::probe::ToolSupport::detect(&cfg, state.capabilities);

    let app = routes::app(state.clone());
    let written = if modes.rest {
        // Готовим сжатые копии фронтенда до открытия портов: первый посетитель
        // должен получить `.br`/`.gz` уже с диска.
        layers::static_cache::precompress_site(cfg.clone()).await?
    } else {
        0
    };
    let tls = if modes.rest {
        Some(config::tls::load(&cfg).await?)
    } else {
        None
    };

    let rest = if modes.rest {
        let (std_http_listener, http_addr) =
            config::port::bind_available_port(cfg.serve.http_addr()?, cfg.serve.bind_attempts)?;
        let (std_https_listener, https_addr) =
            config::port::bind_available_port(cfg.serve.https_addr()?, cfg.serve.bind_attempts)?;
        let tokio_http_listener = tokio::net::TcpListener::from_std(std_http_listener)?;
        Some((
            tokio_http_listener,
            http_addr,
            std_https_listener,
            https_addr,
        ))
    } else {
        None
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let ipc_http_port = rest
        .as_ref()
        .map(|(_, http_addr, _, _)| http_addr.port())
        .unwrap_or(cfg.serve.http_port);
    let ipc_https_port = rest
        .as_ref()
        .map(|(_, _, _, https_addr)| https_addr.port())
        .unwrap_or(cfg.serve.https_port);

    if modes.ipc {
        match wepics_server::ipc::start(
            state.clone(),
            ipc_http_port,
            ipc_https_port,
            shutdown_rx.clone(),
        )
        .await
        {
            Ok(endpoint) => {
                tracing::info!(target: "wepics_server::ipc", endpoint = %endpoint, "local IPC listening");
            }
            Err(err) if !modes.rest => {
                return Err(format!("local IPC unavailable: {err}").into());
            }
            Err(err) => {
                tracing::warn!(target: "wepics_server::ipc", error = %err, "local IPC unavailable");
            }
        }
    }

    let signal_task = tokio::spawn({
        let shutdown_tx = shutdown_tx.clone();
        async move {
            let signal = shutdown_signal().await;
            tracing::info!(
                target: "wepics_server::server",
                signal,
                "shutdown requested"
            );
            let _ = shutdown_tx.send(true);
        }
    });

    let Some((tokio_http_listener, http_addr, std_https_listener, https_addr)) = rest else {
        wait_for_shutdown(shutdown_rx).await;
        signal_task.abort();
        tracing::info!(target: "wepics_server::server", "server stopped successfully");
        return Ok(());
    };
    let (tls_config, tls_info) = tls.expect("TLS is loaded when REST is enabled");

    config::report::Report {
        config: &cfg,
        capabilities: state.capabilities,
        support: &tool_support,
        tls: tls_info,
        static_written: written,
        http_addr,
        https_addr,
    }
    .print();

    let http_shutdown = shutdown_rx.clone();
    let http_app = app.clone();
    let http_server = async move {
        axum::serve(
            tokio_http_listener,
            http_app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(wait_for_shutdown(http_shutdown))
        .await
        .map_err(Box::<dyn std::error::Error>::from)
    };

    let https_handle = axum_server::Handle::new();
    let https_watch = shutdown_rx.clone();
    let https_handle_task = https_handle.clone();
    tokio::spawn(async move {
        wait_for_shutdown(https_watch).await;
        https_handle_task.graceful_shutdown(Some(Duration::from_secs(10)));
    });

    let https_server = async move {
        axum_server::from_tcp_rustls(std_https_listener, tls_config)?
            .handle(https_handle)
            .serve(app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .map_err(Box::<dyn std::error::Error>::from)
    };

    let timed_shutdown = async {
        wait_for_shutdown(shutdown_rx).await;
        tokio::time::sleep(Duration::from_secs(10)).await;
    };

    let result: Result<(), Box<dyn std::error::Error>> = tokio::select! {
        result = async { tokio::try_join!(http_server, https_server).map(|_| ()) } => result,
        _ = timed_shutdown => {
            signal_task.abort();
            tracing::error!(
                target: "wepics_server::server",
                "server shutdown timed out after 10s"
            );
            return Err("server shutdown timed out".into());
        }
    };

    signal_task.abort();
    match &result {
        Ok(()) => tracing::info!(target: "wepics_server::server", "server stopped successfully"),
        Err(err) => tracing::error!(
            target: "wepics_server::server",
            error = %err,
            "server stopped with an error"
        ),
    }
    result?;

    Ok(())
}

async fn wait_for_shutdown(mut shutdown: watch::Receiver<bool>) {
    if *shutdown.borrow() {
        return;
    }

    while shutdown.changed().await.is_ok() {
        if *shutdown.borrow() {
            return;
        }
    }
}

async fn shutdown_signal() -> &'static str {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut terminate = signal(SignalKind::terminate()).expect("cannot listen for SIGTERM");
        let mut interrupt = signal(SignalKind::interrupt()).expect("cannot listen for SIGINT");

        tokio::select! {
            _ = terminate.recv() => "SIGTERM",
            _ = interrupt.recv() => "SIGINT",
        }
    }

    #[cfg(windows)]
    {
        let mut ctrl_break =
            tokio::signal::windows::ctrl_break().expect("cannot listen for Ctrl+Break");
        let mut ctrl_close = tokio::signal::windows::ctrl_close().expect("cannot listen for close");
        let mut ctrl_shutdown =
            tokio::signal::windows::ctrl_shutdown().expect("cannot listen for shutdown");

        tokio::select! {
            _ = tokio::signal::ctrl_c() => "ctrl-c",
            _ = ctrl_break.recv() => "ctrl-break",
            _ = ctrl_close.recv() => "ctrl-close",
            _ = ctrl_shutdown.recv() => "ctrl-shutdown",
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = tokio::signal::ctrl_c().await;
        "ctrl-c"
    }
}
