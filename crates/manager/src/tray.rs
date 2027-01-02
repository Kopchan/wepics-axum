use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(any(windows, target_os = "macos"))]
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::config::{LauncherConfig, Layout};
use crate::engine;
use crate::platform;
use crate::setup;

const ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/mono/circle64.png");
const REFRESH_EVERY: Duration = Duration::from_secs(2);

struct TrayLock {
    path: PathBuf,
}

impl TrayLock {
    fn acquire(layout: &Layout) -> Result<Self> {
        if let Some(parent) = layout.tray_pid_file.parent() {
            fs::create_dir_all(parent)?;
        }

        for attempt in 0..2 {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&layout.tray_pid_file)
            {
                Ok(mut file) => {
                    writeln!(file, "{}", std::process::id())?;
                    return Ok(Self {
                        path: layout.tray_pid_file.clone(),
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 => {
                    if let Some(pid) = live_pid(&layout.tray_pid_file) {
                        bail!("tray is already running (PID {pid})");
                    }
                    let _ = fs::remove_file(&layout.tray_pid_file);
                }
                Err(err) => {
                    return Err(err).with_context(|| {
                        format!("cannot create {}", layout.tray_pid_file.display())
                    });
                }
            }
        }
        bail!("cannot acquire the tray lock")
    }
}

impl Drop for TrayLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn live_pid(path: &Path) -> Option<u32> {
    let text = fs::read_to_string(path).ok()?;
    let pid: u32 = text.trim().parse().ok()?;
    if platform::process_exists(pid) {
        Some(pid)
    } else {
        let _ = fs::remove_file(path);
        None
    }
}

pub fn running_pid(cfg: &LauncherConfig) -> Option<u32> {
    live_pid(&Layout::new(cfg).tray_pid_file)
}

/// Stop a previously started tray process before updating/removing the files.
pub fn stop_if_running(layout: &Layout) -> Result<()> {
    if let Some(pid) = live_pid(&layout.tray_pid_file) {
        platform::terminate(pid)?;
        let _ = fs::remove_file(&layout.tray_pid_file);
    }
    Ok(())
}

/// Start the tray in a detached process so the terminal prompt returns.
pub fn spawn_detached(cfg: &LauncherConfig) -> Result<()> {
    if let Some(pid) = running_pid(cfg) {
        println!("Tray is already running (PID {pid})");
        return Ok(());
    }

    let exe = std::env::current_exe().context("cannot locate the launcher executable")?;
    let mut command = {
        let mut command = Command::new(&exe);
        command
            .arg("tray")
            .arg("--foreground")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        platform::detach_command(&mut command);
        command
    };

    let child = match command.spawn() {
        Ok(child) => child,
        Err(_) => {
            // Some hosts put children in a job that forbids breakaway. The
            // plain detached flag still works there, it just stays in the job.
            let mut fallback = Command::new(&exe);
            fallback
                .arg("tray")
                .arg("--foreground")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            platform::detach_command_with(&mut fallback, false);
            fallback.spawn().context("cannot start the tray process")?
        }
    };
    println!("Tray started (PID {})", child.id());
    Ok(())
}

struct TrayUi {
    cfg: LauncherConfig,
    layout: Layout,
    status_item: MenuItem,
    start_item: MenuItem,
    stop_item: MenuItem,
    restart_item: MenuItem,
    open_item: MenuItem,
    autostart_item: CheckMenuItem,
    tray: TrayIcon,
    last_refresh: Instant,
}

impl TrayUi {
    fn new(cfg: LauncherConfig) -> Result<Self> {
        let layout = Layout::new(&cfg);
        let status_item = MenuItem::with_id("status", "Status...", false, None);
        let open_item = MenuItem::with_id("open", "Open in browser", true, None);
        let start_item = MenuItem::with_id("start", "Start", true, None);
        let stop_item = MenuItem::with_id("stop", "Stop", true, None);
        let restart_item = MenuItem::with_id("restart", "Restart", true, None);
        let logs_item = MenuItem::with_id("logs", "Show logs", true, None);
        let autostart_item = CheckMenuItem::with_id(
            "autostart",
            "Autostart",
            true,
            platform::autostart_enabled(),
            None,
        );
        let config_item = MenuItem::with_id("config", "Edit launcher configuration", true, None);
        let folder_item = MenuItem::with_id("folder", "Open install folder", true, None);
        let quit_item = MenuItem::with_id("quit", "Quit", true, None);

        let menu = Menu::new();
        menu.append_items(&[
            &status_item,
            &PredefinedMenuItem::separator(),
            &open_item,
            &start_item,
            &stop_item,
            &restart_item,
            &PredefinedMenuItem::separator(),
            &logs_item,
            &autostart_item,
            &config_item,
            &folder_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])?;

        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Wepics Server")
            // macOS has a single mouse button, so the menu opens on click.
            // Windows/Linux: left opens the browser, right opens the menu.
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .with_menu_on_right_click(true);
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(load_icon()?);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(load_icon()?);
        let tray = builder
            .build()
            .context("cannot create the tray icon (no system tray available?)")?;

        let mut ui = Self {
            cfg,
            layout,
            status_item,
            start_item,
            stop_item,
            restart_item,
            open_item,
            autostart_item,
            tray,
            last_refresh: Instant::now(),
        };
        ui.refresh();
        Ok(ui)
    }

    fn refresh(&mut self) {
        let status = engine::status(&self.cfg, &self.layout);
        let running = status.is_running();
        if running {
            engine::set_resume_requested(&self.layout, true);
        }
        let line = engine::status_line(&self.cfg, &self.layout);
        self.status_item.set_text(format!("Status: {line}"));
        self.start_item.set_enabled(!running);
        self.stop_item.set_enabled(running);
        self.restart_item.set_enabled(running);
        self.open_item.set_enabled(running);
        self.autostart_item
            .set_checked(platform::autostart_enabled());
        let _ = self
            .tray
            .set_tooltip(Some(format!("Wepics Server - {line}")));
        self.last_refresh = Instant::now();
    }

    /// Returns true when the tray should exit.
    fn handle_menu(&mut self, id: &str) -> bool {
        if id == "quit" {
            let running = engine::status(&self.cfg, &self.layout).is_running();
            if running {
                if let Err(err) = engine::stop(&self.cfg, &self.layout) {
                    self.status_item.set_text(format!("Error: {err}"));
                    return false;
                }
                // Remember that the server was running when the tray exited,
                // so the next tray launch (Start menu/autostart) restores it.
                engine::set_resume_requested(&self.layout, true);
            } else {
                engine::set_resume_requested(&self.layout, false);
            }
            return true;
        }

        let action = match id {
            "open" => engine::open(&self.cfg, &self.layout),
            "start" => engine::start_from_tray(&mut self.cfg, &self.layout),
            "stop" => engine::stop(&self.cfg, &self.layout),
            "restart" => engine::restart_from_tray(&mut self.cfg, &self.layout),
            "logs" => {
                let target = if self.layout.console_log.is_file() {
                    self.layout.console_log.clone()
                } else {
                    self.layout.logs_dir.clone()
                };
                platform::open_path(&target)
            }
            "autostart" => self.toggle_autostart(),
            "config" => setup::edit_config(&self.cfg, &self.layout),
            "folder" => {
                let _ = std::fs::create_dir_all(&self.layout.install_dir);
                platform::open_path(&self.layout.install_dir)
            }
            _ => Ok(()),
        };

        if let Err(err) = action {
            self.status_item.set_text(format!("Error: {err}"));
            return false;
        }
        self.refresh_data_after_action();
        false
    }

    fn toggle_autostart(&mut self) -> anyhow::Result<()> {
        let enable = !platform::autostart_enabled();
        if enable {
            platform::enable_autostart(&self.layout.launcher_binary(), true)?;
            self.cfg.startup.enabled = true;
            self.cfg.startup.with_tray = true;
        } else {
            platform::disable_autostart()?;
            self.cfg.startup.enabled = false;
        }
        self.cfg.save_to(&self.layout.config_path)?;
        Ok(())
    }

    fn refresh_data_after_action(&mut self) {
        if let Ok(cfg) = LauncherConfig::load() {
            self.cfg = cfg;
            self.layout = Layout::new(&self.cfg);
        }
        self.refresh();
    }

    fn handle_click(&mut self, button: tray_icon::MouseButton, state: tray_icon::MouseButtonState) {
        #[cfg(target_os = "macos")]
        {
            let _ = (button, state);
        }
        #[cfg(not(target_os = "macos"))]
        {
            if button == tray_icon::MouseButton::Left && state == tray_icon::MouseButtonState::Up {
                let _ = engine::open(&self.cfg, &self.layout);
            }
        }
    }

    fn due(&self) -> bool {
        self.last_refresh.elapsed() >= REFRESH_EVERY
    }
}

fn load_icon() -> Result<Icon> {
    let image = image::load_from_memory(ICON_PNG)
        .context("cannot decode the tray icon")?
        .to_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).map_err(|err| anyhow::anyhow!("{err}"))
}

#[cfg(any(windows, target_os = "macos"))]
enum UserEvent {
    Menu(MenuEvent),
    Tray(tray_icon::TrayIconEvent),
}

#[cfg(any(windows, target_os = "macos"))]
impl winit::application::ApplicationHandler<UserEvent> for TrayUi {
    fn resumed(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {}

    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _window_id: winit::window::WindowId,
        _event: winit::event::WindowEvent,
    ) {
    }

    fn user_event(&mut self, event_loop: &winit::event_loop::ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Menu(event) => {
                if self.handle_menu(event.id.0.as_str()) {
                    event_loop.exit();
                }
            }
            UserEvent::Tray(tray_icon::TrayIconEvent::Click {
                button,
                button_state,
                ..
            }) => self.handle_click(button, button_state),
            UserEvent::Tray(_) => {}
        }
    }

    fn new_events(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        cause: winit::event::StartCause,
    ) {
        if matches!(cause, winit::event::StartCause::ResumeTimeReached { .. }) && self.due() {
            self.refresh();
        }
    }

    fn about_to_wait(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let wait = REFRESH_EVERY.saturating_sub(self.last_refresh.elapsed());
        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
            Instant::now() + wait.max(Duration::from_millis(100)),
        ));
    }
}

pub fn run(cfg: LauncherConfig) -> Result<()> {
    let layout = Layout::new(&cfg);
    let restore_server = engine::resume_requested(&layout);
    let _lock = TrayLock::acquire(&layout)?;
    let mut ui = TrayUi::new(cfg)?;
    if restore_server && !engine::status(&ui.cfg, &ui.layout).is_running() {
        if let Err(err) = engine::start_from_tray(&mut ui.cfg, &ui.layout) {
            ui.status_item.set_text(format!("Error: {err}"));
        }
        ui.refresh();
    }

    #[cfg(any(windows, target_os = "macos"))]
    {
        use winit::event_loop::EventLoop;

        let event_loop = EventLoop::<UserEvent>::with_user_event()
            .build()
            .context("cannot create the tray event loop")?;
        let menu_proxy = event_loop.create_proxy();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let _ = menu_proxy.send_event(UserEvent::Menu(event));
        })));
        let tray_proxy = event_loop.create_proxy();
        tray_icon::TrayIconEvent::set_event_handler(Some(move |event| {
            let _ = tray_proxy.send_event(UserEvent::Tray(event));
        }));
        event_loop
            .run_app(&mut ui)
            .context("tray event loop failed")?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut quit = false;
        while !quit {
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if ui.handle_menu(event.id.0.as_str()) {
                    quit = true;
                    break;
                }
            }
            while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
                if let tray_icon::TrayIconEvent::Click {
                    button,
                    button_state,
                    ..
                } = event
                {
                    ui.handle_click(button, button_state);
                }
            }
            if ui.due() {
                ui.refresh();
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    Ok(())
}
