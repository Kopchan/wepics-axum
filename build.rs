//! Extra link metadata for the `vips` crate on MSVC with a manual install.
//!
//! `vips-sys` links `vips.lib` and, on MSVC, relies on vcpkg to also pull in the
//! GLib/GObject import libraries that the safe wrapper calls (`g_free`,
//! `g_object_unref`, `g_signal_connect_data`). Providing `LIBVIPS_LIB_DIR`
//! (as done for a scoop/native libvips install) bypasses vcpkg, so the GLib
//! import libraries next to `vips.lib` have to be named here.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    // `sqlx::migrate!` embeds the migration list at compile time; make Cargo
    // rebuild when a migration file is added or changed.
    println!("cargo:rerun-if-changed=migrations");
    embed_windows_icon();
    link_vips_msvc();
    link_vips_unix();
}

/// Finds a bundled libvips at run time on Unix.
///
/// A portable build keeps libvips in `tools/vips/lib`, not in the default
/// loader path. Since the binary links `libvips.so`/`libvips.dylib` normally,
/// the loader resolves it before `main` runs, so the prefix has to be baked in
/// as an `$ORIGIN`-relative rpath. Several entries cover the installed layout
/// (`tools/` beside the executable), `cargo run` (`target/<profile>`) and
/// tests (`target/<profile>/deps`).
fn link_vips_unix() {
    println!("cargo:rerun-if-env-changed=LIBVIPS_LIB_DIR");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if !matches!(target_os.as_str(), "linux" | "macos" | "freebsd") {
        return;
    }
    if env::var_os("LIBVIPS_LIB_DIR").is_none() {
        return;
    }

    let origin = if target_os == "macos" {
        "@loader_path"
    } else {
        "$ORIGIN"
    };
    for suffix in [
        "tools/vips/lib",
        "../tools/vips/lib",
        "../../tools/vips/lib",
        "../../../tools/vips/lib",
        "../lib/tools/vips/lib",
    ] {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{origin}/{suffix}");
    }
}

fn link_vips_msvc() {
    println!("cargo:rerun-if-env-changed=LIBVIPS_LIB_DIR");
    println!("cargo:rustc-check-cfg=cfg(wepics_delay_load_vips)");

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let Ok(lib_dir) = env::var("LIBVIPS_LIB_DIR") else {
        // vcpkg (or another discovery path) supplies the metadata itself.
        return;
    };

    println!("cargo:rustc-link-search=native={lib_dir}");
    for lib in ["libgobject-2.0", "libgio-2.0", "libglib-2.0"] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }

    // The Windows archive ships `libvips.lib`, while `vips-sys` asks the linker
    // for `vips.lib`. Link against a copy with the expected name.
    let lib_dir = Path::new(&lib_dir);
    let expected = lib_dir.join("vips.lib");
    if !expected.is_file() {
        let source = lib_dir.join("libvips.lib");
        if source.is_file() {
            let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
            let copy = out_dir.join("vips.lib");
            fs::copy(&source, &copy).expect("copy libvips.lib to vips.lib");
            println!("cargo:rustc-link-search=native={}", out_dir.display());
            println!("cargo:rerun-if-changed={}", source.display());
        }
    }

    // A bundled build keeps libvips in `tools/vips`, not next to the exe.
    // Windows resolves the exe's static imports before `main`, so the DLLs
    // would not be found there. Delay-loading them lets the server install a
    // DLL search hook first; the hook lives in `config::vips`.
    let lib_dir = Path::new(&lib_dir);
    let vips = import_library_dll(&lib_dir.join("libvips.lib"), "libvips-")
        .unwrap_or_else(|| "libvips-42.dll".to_string());
    let glib = import_library_dll(&lib_dir.join("libglib-2.0.lib"), "libglib-2.0-")
        .unwrap_or_else(|| "libglib-2.0-0.dll".to_string());
    let gobject = import_library_dll(&lib_dir.join("libgobject-2.0.lib"), "libgobject-2.0-")
        .unwrap_or_else(|| "libgobject-2.0-0.dll".to_string());

    for dll in [vips, glib, gobject] {
        println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}");
    }
    println!("cargo:rustc-link-lib=delayimp");
    println!("cargo:rustc-cfg=wepics_delay_load_vips");
}

/// Reads the DLL name recorded in a MSVC import library.
fn import_library_dll(path: &Path, prefix: &str) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let start = text.find(prefix)?;
    let tail = &text[start..];
    let end = tail.find(".dll")? + ".dll".len();
    let name = &tail[..end];

    name.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        .then(|| name.to_string())
}

#[cfg(not(target_os = "windows"))]
fn embed_windows_icon() {}

#[cfg(target_os = "windows")]
fn embed_windows_icon() {
    println!("cargo:rerun-if-changed=public/assets/icon");

    let ico_path = Path::new("public/assets/icon/app.ico");
    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
    let sizes = [24, 32, 48, 64, 96, 128, 192, 256];

    for size in sizes {
        let png_path = format!("public/assets/icon/app{}.png", size);
        if Path::new(&png_path).exists()
            && let Ok(img) = image::open(&png_path)
        {
            let rgba = img.into_rgba8();
            let icon_image = ico::IconImage::from_rgba_data(size, size, rgba.into_raw());
            icon_dir.add_entry(ico::IconDirEntry::encode(&icon_image).unwrap());
        }
    }

    if let Ok(file) = fs::File::create(ico_path) {
        let _ = icon_dir.write(file);
    }

    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico_path.to_str().unwrap());
        res.compile().expect("Failed embed icon into .exe");
    }
}
