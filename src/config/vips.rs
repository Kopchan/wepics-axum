//! Process-wide libvips initialization.
//!
//! `vips_init` must run before any libvips call, but only once per process. The
//! binary initializes eagerly at startup for a clear error message; tests and
//! tools that only link the library reach this helper first instead.

use std::sync::OnceLock;

static STATE: OnceLock<Result<(), String>> = OnceLock::new();

/// Initializes libvips if needed. Errors are cached, so a broken installation
/// is reported once and not retried on every request.
pub fn ensure() -> Result<(), String> {
    configure_dll_loading();
    configure_prefix();

    STATE
        .get_or_init(|| {
            vips::init(Some("wepics-axum"))
                .map_err(|err| format!("Failed initialize libvips: {err}"))?;
            tune();
            Ok(())
        })
        .clone()
}

/// Points libvips at the bundled prefix on Unix.
///
/// `vips_init` prefers `VIPSHOME` over the configure-time prefix, which is what
/// makes a relocated libvips find its `lib/vips-modules-*` loaders. Call this
/// before the tokio runtime starts so the environment is still single-threaded;
/// [`ensure`] repeats it for tests and tools that link the library directly.
pub fn configure_prefix() {
    #[cfg(unix)]
    {
        if std::env::var_os("VIPSHOME").is_some() {
            return;
        }
        if let Some(dir) = bundled_prefix() {
            // SAFETY: startup calls this before worker threads exist, and the
            // variable is only written when it is still unset.
            unsafe { std::env::set_var("VIPSHOME", dir) };
        }
    }
}

/// Locations that may hold a bundled libvips prefix on Unix.
#[cfg(unix)]
fn bundled_prefix() -> Option<std::path::PathBuf> {
    let mut dirs = Vec::new();

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        // Installed layout: <exe>/tools/vips.
        dirs.push(dir.join("tools").join("vips"));
        dirs.push(dir.join("..").join("tools").join("vips"));
        dirs.push(dir.join("..").join("..").join("tools").join("vips"));
        dirs.push(dir.join("..").join("lib").join("tools").join("vips"));
    }

    if let Ok(cwd) = std::env::current_dir() {
        // `cargo run`/`cargo test` keep the fetched tools in the repository.
        dirs.push(cwd.join("tools").join("vips"));
        dirs.push(cwd.join("runtime").join("tools").join("vips"));
    }

    dirs.into_iter()
        .find(|dir| has_vips_library(&dir.join("lib")))
}

/// True when `dir` contains a bundled `libvips*` shared library.
#[cfg(unix)]
fn has_vips_library(dir: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };

    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name.starts_with("libvips.so")
            || name.starts_with("libvips-cpp.so")
            || (name.starts_with("libvips") && name.ends_with(".dylib"))
    })
}

/// Points the delay-load hook at the bundled libvips directory.
///
/// The hook is only linked into MSVC builds that set `LIBVIPS_LIB_DIR`, which
/// is what `just build-bundled` does. Other builds keep the normal import
/// table and find libvips through the application directory or `PATH`.
fn configure_dll_loading() {
    #[cfg(all(windows, target_env = "msvc", wepics_delay_load_vips))]
    delay_load::configure();
}

#[cfg(all(windows, target_env = "msvc", wepics_delay_load_vips))]
mod delay_load {
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;

    unsafe extern "system" {
        fn SetDllDirectoryW(path: *const u16) -> i32;
    }

    /// Adds the bundled libvips directory to the DLL search path.
    ///
    /// This runs before the first `vips::` call, so the delay-load helper for
    /// `libvips-42.dll` and its GLib imports finds them in `tools/vips`.
    pub fn configure() {
        for directory in candidate_dirs() {
            if !directory.is_dir() {
                continue;
            }

            let wide: Vec<u16> = directory
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY: `wide` is a NUL-terminated absolute path.
            unsafe {
                SetDllDirectoryW(wide.as_ptr());
            }
            return;
        }
    }

    /// Locations that may hold the bundled libvips DLLs.
    fn candidate_dirs() -> Vec<PathBuf> {
        let mut dirs = Vec::new();

        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            // Installed layout: <exe>/tools/vips.
            dirs.push(dir.join("tools").join("vips"));
            dirs.push(dir.join("tools").join("vips").join("bin"));
            // Development layout after `just tools-stage`.
            dirs.push(dir.join("runtime").join("tools").join("vips"));
        }

        if let Ok(cwd) = std::env::current_dir() {
            // `cargo run`/`cargo test`: the exe lives under target/, the tools
            // stay in the repository.
            dirs.push(cwd.join("runtime").join("tools").join("vips"));
            dirs.push(cwd.join("tools").join("vips").join("bin"));
            dirs.push(cwd.join("tools").join("vips"));
        }

        dirs
    }
}

/// Keeps libvips from hoarding memory between requests.
///
/// The default operation cache holds up to ~100 MB of compute nodes, which made
/// a preview benchmark peak above the old renderer. Rendered previews are kept
/// on disk, so nothing is gained by keeping their pipeline graphs in RAM.
fn tune() {
    vips::set_max_operations(0);
    vips::set_max_mem_bytes(0);
}
