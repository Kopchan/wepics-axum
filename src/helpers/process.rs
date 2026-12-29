//! Child process and preview-worker helpers.

use std::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
#[cfg(windows)]
const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;

/// Relative OS scheduling priority for preview work.
///
/// Preview jobs run below the server's API handlers so a busy preview queue
/// cannot starve HTTP/IPC requests, even on a single-core machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessPriority {
    /// Image/thumbnail workers and video-frame extraction.
    BelowNormal,
    /// Lowest-priority video transcodes.
    Idle,
}

impl ProcessPriority {
    #[cfg(windows)]
    fn flag(self) -> u32 {
        match self {
            Self::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
            Self::Idle => IDLE_PRIORITY_CLASS,
        }
    }

    #[cfg(unix)]
    fn nice(self) -> i32 {
        match self {
            Self::BelowNormal => 10,
            Self::Idle => 19,
        }
    }
}

/// Creates a command that does not open a console window for the child.
///
/// The server is normally started detached (without a console). A console
/// child such as `ffmpeg`, `ffprobe` or the vips CLI would otherwise get a
/// brand-new console window that flashes for a moment.
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    hide_console(&mut command);
    command
}

/// Applies the hidden-console flag to an existing command on Windows.
pub fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

/// Applies the hidden-console flag to a Tokio command on Windows.
pub fn hide_tokio_console(command: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

/// Starts a blocking command with a lower OS scheduling priority.
///
/// On Windows this also keeps the hidden-console flag because creation flags
/// are replaced as a whole. On Unix it sets `nice` in the child before exec.
pub fn lower_command_priority(command: &mut Command, priority: ProcessPriority) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW | priority.flag());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let nice = priority.nice();
        // SAFETY: `nice` is async-signal-safe and only touches the child's
        // scheduling priority between fork and exec.
        unsafe {
            command.pre_exec(move || {
                libc::nice(nice);
                Ok(())
            });
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (command, priority);
    }
}

/// Starts a Tokio child process with a lower OS scheduling priority.
pub fn lower_tokio_command_priority(
    command: &mut tokio::process::Command,
    priority: ProcessPriority,
) {
    #[cfg(windows)]
    {
        command.creation_flags(CREATE_NO_WINDOW | priority.flag());
    }
    #[cfg(unix)]
    {
        let nice = priority.nice();
        // SAFETY: see `lower_command_priority`.
        unsafe {
            command.pre_exec(move || {
                libc::nice(nice);
                Ok(())
            });
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (command, priority);
    }
}

/// Runs a blocking preview render on a dedicated low-priority worker thread.
///
/// Tokio's shared blocking pool would otherwise mix CPU-heavy libvips work
/// with unrelated blocking tasks and keep default process priority.
pub async fn spawn_preview_thread<F, T>(name: &str, f: F) -> Result<T, String>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    let thread_name = format!("wepics-{name}");
    std::thread::Builder::new()
        .name(thread_name)
        .spawn(move || {
            lower_current_thread_priority();
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(panic_text);
            let _ = tx.send(outcome);
        })
        .map_err(|err| format!("cannot start {name} worker: {err}"))?;

    match rx.await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(err)) => Err(err),
        Err(err) => Err(format!("{name} worker stopped: {err}")),
    }
}

fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "worker panicked".to_string()
    }
}

fn lower_current_thread_priority() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: pseudo-handle for the current thread is always valid.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
    }
    #[cfg(unix)]
    {
        // nice() applies to the calling thread on Linux and is harmless on
        // other Unix systems where it affects the process.
        unsafe {
            libc::nice(5);
        }
    }
}
