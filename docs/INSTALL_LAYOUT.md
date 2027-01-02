# Installation layout and path resolution

This document describes the planned local-user and system-wide installation
layouts, the backward-compatible all-in-one layout, and the shared path
resolution model used by the launcher and the server.

## Goals

- User-scope installation is the primary mode and requires no administrator
  rights.
- System-scope installation remains supported by both `wepics-get` and the
  native installers (NSIS/MSI/DEB/AppImage/DMG).
- Application code/resources, mutable data, configuration, cache, logs and
  runtime state are separated.
- OS conventions are followed:
  - Windows: Known Folders (`LocalAppData`, `RoamingAppData`, `Programs`,
    Start Menu, ProgramData, Program Files).
  - Linux: XDG Base Directory variables with absolute-path validation and
    standard fallbacks.
  - macOS: `~/Applications`, `~/Library/Application Support`, `Caches`, `Logs`,
    `LaunchAgents`; system equivalents under `/Library` and `/private/var/run`.
- A shared path resolver in `crates/paths` hides OS conventions and leaves
  room for sandboxed variants (MSIX/AppX, Flatpak, Snap, macOS App Sandbox).
- The old "everything in one folder" layout stays supported. In that layout
  the launcher config is `<root>/data/config/launcher.toml`.
- `public/` is no longer used as a directory name. The default site files are
  `site/` (or `Site/` in installed Windows/macOS layouts); user overrides live
  in `<data>/site-override/` (`<data>/SiteOverride/` in installed
  Windows/macOS layouts).
- Installed layouts use UpperCamelCase folder names on Windows and macOS and
  kebab-case on Linux. The all-in-one/portable layout uses lowercase
  kebab-case folder names on every OS, including `shims/`.

## Windows — user installation

```text
%LOCALAPPDATA%\Programs\Wepics\
    Server\
        wepics-server.exe
        wepics-launcher.exe
        Tools\{ffmpeg,vips,LICENSES}
        Site\                          default site resources
    App\{...}                          future GUI application
    Shims\                             added to user PATH only on request
        wepics-launcher.cmd            runs ..\Server\wepics-launcher.exe
        wepics.cmd                     alias; future App CLI takes precedence

%APPDATA%\Wepics\                      roaming configuration
    Server\Configs\
        launcher.toml
        server.toml
    App\Configs\
        app.toml                       desktop app configuration

%LOCALAPPDATA%\Wepics\                 local data/state
    Server\
        Database\
            wepics.db (-wal, -shm)
            Libraries\index-<id>.db     portable library exports (index/tags)
        Media\                         default internal media root
            .wepics/index.db           embeddable export index/tags
            Users\<id>\
                .wepics/index.db
        SiteOverride\                  user overrides of default Site files
        Certificate\{cert,key}.pem
        Cache\{Thumbs,Transc,Frames,Site}\
        Logs\
        Run\                           pid files; named pipe in the future
    App\Logs\                          wepics-app.<date>.log

%APPDATA%\Microsoft\Windows\Start Menu\Programs\Wepics\
    Wepics Server.lnk -> %LOCALAPPDATA%\Programs\Wepics\Server\wepics-launcher.exe
    Wepics.lnk        -> %APPDATA%\Programs\Wepics\App\wepics.exe   (future)

%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Wepics.lnk   optional autostart

HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Wepics.Server
HKCU\Environment\Path += %LOCALAPPDATA%\Programs\Wepics\Shims          only on request
```

Windows notes:

- `wepics-get.exe` is a bootstrap/downloader asset only and is not copied into
  `Server\`.
- `wepics.cmd` dispatches to `..\App\wepics.exe` when the future App exists,
  otherwise to `..\Server\wepics-launcher.exe`; `wepics-launcher.cmd` always
  starts the launcher.
- The shim scripts only launch binaries. Update/uninstall discovery checks both
  the new `wepics-launcher.exe` and a legacy `wepics.exe` in the install
  directory.
- The uninstall registry entry uses a stable `Wepics.Server` key for both user
  (`HKCU`) and machine (`HKLM`) installs, with `UninstallString` pointing at
  `wepics-launcher.exe uninstall` (and a quiet variant).
- The certificate directory/files and database directory are restricted to the
  installing user via ACLs.

## Linux — user installation

```text
~/.local/opt/wepics/                   code/resources (local convention, not XDG)
    server/
        wepics-server
        wepics-launcher
        tools/{ffmpeg,vips,LICENSES}
        site/                          default site resources
    app/{...}                          future GUI application

~/.local/bin/                          optional PATH integration
    wepics -> ../opt/wepics/server/wepics-launcher
    # the single CLI symlink; a future App CLI may replace its target

~/.local/share/applications/wepics-app.desktop          future App menu entry
~/.local/share/icons/hicolor/.../wepics.png
~/.config/systemd/user/wepics-server.service            optional user service
~/.config/autostart/wepics-launcher.desktop             optional XDG autostart

~/.config/wepics/                      $XDG_CONFIG_HOME/wepics
    server/launcher.toml
    server/server.toml
    app/app.toml

~/.local/share/wepics/                 $XDG_DATA_HOME/wepics
    server/
        database/
            wepics.db (-wal, -shm)
            libraries/index-<id>.db     portable library exports (index/tags)
        media/                         default internal media root
            .wepics/index.db
            users/<id>/.wepics/index.db
        site-override/                 user overrides of default site files
        certificate/{cert,key}.pem     0700 dir, 0600 files
    app/{...}

~/.cache/wepics/                       $XDG_CACHE_HOME/wepics
    server/{thumbs,transc,frames,site}/
    app/{...}

~/.local/state/wepics/                 $XDG_STATE_HOME/wepics
    server/logs/
    app/logs/wepics-app.<date>.log

$XDG_RUNTIME_DIR/wepics/               /run/user/<uid>/wepics
    server/{server.sock,*.pid}
    app/{...}
```

Linux notes:

- Relative values in XDG environment variables are ignored; defaults are
  `~/.config`, `~/.local/share`, `~/.cache`, `~/.local/state`, and
  `~/.local/bin` when `XDG_BIN_HOME` is not set.
- `XDG_RUNTIME_DIR` fallback is `<state>/run/`.
- Certificate directories are `0700` and files `0600`; config files containing
  secrets should be `0600` as well.
- `wepics` is the single CLI symlink; its target may later move to the App CLI
  without changing user scripts.

## macOS — user installation

```text
~/Applications/
    Wepics Server.app/
        Contents/
            Info.plist
            MacOS/{wepics-server,wepics-launcher}
            Helpers/Tools/{ffmpeg,vips,LICENSES}
            Resources/Site/             default site resources
    Wepics.app/                         future GUI application

~/Library/LaunchAgents/<bundle-id>.wepics-server.plist   optional LaunchAgent

~/bin/                                  optional PATH integration; not in default PATH

~/Library/Application Support/Wepics/
    Server/
        Configs/
            launcher.toml
            server.toml
        Database/
            wepics.db (-wal, -shm)
            Libraries/index-<id>.db
        Media/
            .wepics/index.db
            Users/<id>/.wepics/index.db
        SiteOverride/                   user overrides of default site files
        Certificate/{cert,key}.pem      0700 dir, 0600 files
    App/{...}

~/Library/Caches/Wepics/
    Server/{Thumbs,Transc,Frames,Site}/
    App/{...}

~/Library/Logs/Wepics/
    Server/
    App/{...}

$TMPDIR/WepicsServer/                   run time/pid files, 0700
```

macOS notes:

- The launcher and server resolve `Helpers/Tools` and `Resources/Site` inside
  the `.app` bundle.
- The default installation is a user `.app` under `~/Applications`; macOS has
  no global uninstall list, so removal uses `wepics-launcher uninstall` (or
  moving the `.app` to Trash plus removing the LaunchAgent).
- Code signing/notarization of a future `.app` must include the nested server
  binary and tools.

## Windows — system installation

```text
%ProgramFiles%\Wepics\
    Server\
        wepics-server.exe
        wepics-launcher.exe
        Tools\{ffmpeg,vips,LICENSES}
        Site\
    App\
    Shims\

%ProgramData%\Wepics\Server\
    Configs\{launcher.toml,server.toml}
    Database\{wepics.db,Libraries\index-<id>.db}
    Media\{.wepics/index.db,Users\<id>\.wepics/index.db}
    SiteOverride\
    Certificate\{cert,key}.pem
    Cache\{Thumbs,Transc,Frames,Site}\
    Logs\
    Run\

%ProgramData%\Microsoft\Windows\Start Menu\Programs\Wepics\
    Wepics Server.lnk
    Wepics.lnk

HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Wepics.Server
HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment\Path += %ProgramFiles%\Wepics\Shims
```

Windows system notes:

- Autostart uses Task Scheduler for all-users starts; the Startup-folder
  shortcut is the user-scope mechanism.
- `Shims` (not `bin`) is the only directory added to the machine PATH.

## Linux — system installation

```text
/usr/libexec/wepics/
    wepics-server
    wepics-launcher
    tools/{ffmpeg,vips}
/usr/share/wepics/site/                 default site resources (XDG_DATA_DIRS)
/usr/share/doc/wepics/                  documentation and licenses
/usr/bin/wepics                         CLI symlink/wrapper
/usr/share/applications/wepics-app.desktop
/usr/share/icons/hicolor/.../wepics.png
/usr/lib/systemd/system/wepics-server.service

/etc/wepics/
    launcher.toml
    server.toml

/var/lib/wepics/                        StateDirectory, user wepics, 0700
    database/{wepics.db,Libraries/index-<id>.db}
    media/{.wepics/index.db,users/<id>/.wepics/index.db}
    site-override/
    certificate/{cert,key}.pem

/var/cache/wepics/                      CacheDirectory
    server/{thumbs,transc,frames,site}/

/var/log/wepics/                        LogsDirectory
    server/

/run/wepics/                            RuntimeDirectory
    server.sock
    *.pid
```

Linux system notes:

- The systemd unit uses `User=wepics`, `StateDirectory=wepics`,
  `CacheDirectory=wepics`, `LogsDirectory=wepics`,
  `RuntimeDirectory=wepics`, and `ConfigurationDirectory=wepics`.
- `/usr/libexec/wepics` is the single canonical location for binaries/tools.

## macOS — system installation

```text
/Applications/
    Wepics Server.app/Contents/
        Info.plist
        MacOS/{wepics-server,wepics-launcher}
        Helpers/Tools/{ffmpeg,vips,LICENSES}
        Resources/Site/
    Wepics.app/

/Library/LaunchDaemons/<bundle-id>.wepics-server.plist   UserName=_wepics

/Library/Application Support/Wepics/Server/
    Configs/{launcher.toml,server.toml}
    Database/{wepics.db,Libraries/index-<id>.db}
    Media/{.wepics/index.db,Users/<id>/.wepics/index.db}
    SiteOverride/
    Certificate/{cert,key}.pem          _wepics, 0600/0700

/Library/Caches/Wepics/Server/{Thumbs,Transc,Frames,Site}/
/Library/Logs/Wepics/Server/
/private/var/run/wepics/                server.sock, *.pid
```

macOS system notes:

- The LaunchDaemon runs as a dedicated `_wepics` user and owns the data/cert
  directories.
- Paths with spaces (`/Library/Application Support`) are handled by the path
  abstraction and unit/plist quoting.

## All-in-one / portable layout (backward compatible)

Both the server and launcher support an entire install packed into one folder.
Relative paths resolve against that application root. Folder names in this
layout are lowercase kebab-case on every OS.

```text
<app-root>/
    wepics-server(.exe)
    wepics-launcher(.exe)       legacy name: wepics.exe
    site/                       default site resources
    tools/                      ffmpeg/vips/LICENSES
    shims/                      optional PATH integration
        # Windows:
        wepics-launcher.cmd     runs ..\wepics-launcher.exe
        wepics.cmd              alias; future App CLI takes precedence
        # Linux/macOS:
        wepics-server -> ../wepics-server
        wepics -> ../wepics-launcher
    data/
        config/
            launcher.toml       launcher configuration
            server.toml         server configuration (legacy: config.toml)
        database/
            wepics.db (-wal, -shm)
            libraries/index-<id>.db
        media/                  default internal media root
            .wepics/index.db
            users/<id>/.wepics/index.db
        site-override/          user overrides of default site files
        certificate/{cert,key}.pem
        cache/{thumbs,transc,frames,site}/
        logs/
        run/
    media/                      legacy default media location
```

Backward compatibility:

- Legacy files are read when the new file is absent:
  - `<root>/wepics.exe` (legacy launcher binary);
  - `<root>/launcher.toml`;
  - `<root>/data/config/config.toml`;
  - `<root>/public/` as the old site resource directory.
- New paths take priority over legacy ones. A legacy config is read as a
  fallback and can be migrated/copied to the new location later; it is not
  required for new installations.
- The all-in-one layout is detected when the launcher finds
  `<exe_dir>/data/config/launcher.toml` (or legacy markers) next to the
  executable; the server looks for `<exe_dir>/data/config/server.toml`
  (fallback `config.toml`) before OS config paths.
- On Linux/macOS the links in `shims/` are relative symlinks; on Windows they
  are `.cmd` wrappers. Only `shims/` is added to PATH when PATH integration is
  enabled.

## Development checkout

Development keeps local state under `crates/server/` so the repository root
stays free of runtime folders:

```text
crates/server/data/          config, SQLite database, media, cache, logs, run and
                             data/site-override/
crates/server/migrations/    shared SQLite schema migrations
crates/server/site/          generated frontend bundle from `web/` (ignored)
crates/server/tools/         staged FFmpeg/vips/LICENSES (ignored)
crates/server/tools/sources/ downloaded media tool sources and cache (ignored)
web/                         frontend sources (Vue + Vite, pnpm)
```

The server and launcher resolve this layout automatically when started from
the repository root, treating `crates/server/` as the portable application
root.

## Path resolution order

### Launcher configuration discovery

1. Explicit override: `WEPICS_LAUNCHER_CONFIG` or CLI `--config`.
2. All-in-one: `<exe_dir>/data/config/launcher.toml`.
3. Legacy all-in-one: `<exe_dir>/launcher.toml`,
   `<exe_dir>/data/config/config.toml` (fallback markers).
4. OS user config:
   - Windows: `%APPDATA%\Wepics\Server\Configs\launcher.toml`
   - Linux: `$XDG_CONFIG_HOME/wepics/server/launcher.toml`
   - macOS: `~/Library/Application Support/Wepics/Server/Configs/launcher.toml`
5. If none exists, choose the layout based on the installation:
   - portable/all-in-one: create `<exe_dir>/data/config/launcher.toml`;
   - installed local/system: create in the OS config location.

### Server configuration discovery

1. Explicit override: `--path-config`, `PATH_CONFIG`.
2. All-in-one: `<exe_dir>/data/config/server.toml`, fallback
   `<exe_dir>/data/config/config.toml`.
3. OS config path (`.../Server/Configs/server.toml`, legacy `config.toml`).
4. If none exists, create defaults in the OS config path (or in
   `./data/config` when running in portable/all-in-one mode).

After the config file is chosen, explicit CLI/environment path overrides still
apply (`--path-data`, `--path-media`, `--path-cache`, `--path-database`,
`--path-config`). Relative paths in all-in-one mode resolve against the
application root; absolute paths are used as-is.

## Shared path resolver

The launcher, installer and server share the path resolver in
`crates/paths` (`wepics-paths`), with a pure resolver that takes the executable
path, environment variables, and optional config hints:

```rust
enum Backend {
    Portable,          // all-in-one discovery
    WindowsKnownFolders,
    Xdg,
    MacLibrary,
    MsixAppx,          // future: ApplicationData.LocalFolder/RoamingFolder
    Flatpak,           // future: sandboxed XDG/HOME, portal paths
    Snap,              // future: SNAP/SNAP_USER_DATA/SNAP_USER_COMMON
    MacAppSandbox,     // future: ~/Library/Containers/<bundle-id>/Data/...
}

struct AppPaths {
    install_root: PathBuf,      // Server/App install root
    server_bin_dir: PathBuf,
    tools_dir: PathBuf,
    default_site_dir: PathBuf,  // site/ (defaults)
    config_dir: PathBuf,
    data_dir: PathBuf,
    database_dir: PathBuf,
    library_exports_dir: PathBuf, // Database/Libraries
    media_dir: PathBuf,
    site_override_dir: PathBuf,
    certificate_dir: PathBuf,
    cache_dir: PathBuf,
    logs_dir: PathBuf,
    runtime_dir: PathBuf,
    shim_dir: Option<PathBuf>,
    applications_dir: Option<PathBuf>,
    start_menu_dir: Option<PathBuf>,
    autostart_dir: Option<PathBuf>,
    uninstall_registration: Option<PathBuf>,
}
```

- `resolve_paths(exe_path, env, config_hint)` is a pure function testable with
  temporary env maps (including XDG relative-path rejection).
- Sandbox backends can override the same logical fields without touching
  callers; packaged builds (MSIX/Flatpak/Snap/App Sandbox) supply their
  container paths while keeping the same public API.
- `Layout` becomes a composition of `install_root` + `AppPaths`; legacy
  `resolve_install_dir`/relative `data`/`media` handling maps to `Portable`.

## Integration, shims and uninstall

- `wepics-get` is the primary local-user and system-scope installer; NSIS/MSI
  and Linux/macOS packages remain available as offline/system alternatives.
- PATH integration exposes only command shims:
  - Windows: `Shims\{wepics-launcher.cmd,wepics.cmd}` and only the `Shims`
    directory is added to user/system PATH.
  - Linux: a single `~/.local/bin/wepics` symlink (only when the user enables
    PATH integration).
  - macOS: optional `~/bin` links; `.app` is the primary launch path.
- Start Menu shortcuts, `.desktop` entries/LaunchAgents/systemd units, and
  Windows Uninstall registry entries are created according to the selected
  scope and integration choices.
- `wepics-launcher uninstall [--purge]` stops server/tray, removes autostart,
  PATH shims/links, desktop/Start Menu/registry entries and program files; it
  keeps `data/`/`media/` unless `--purge` is given or the user opts in.
- Update/uninstall checks both `wepics-launcher` and legacy `wepics.exe`
  names; shims themselves do not perform update/uninstall discovery.
- Library database exports (`Libraries/index-<id>.db` and
  `Media/**/.wepics/index.db`) are portable index/tag files for moving or
  importing media folders into other instances, not separate runtime shards.
- `.wepics` and `Users`/`users` are reserved names under the media root and
  must be rejected as album/folder names (case-insensitively where the
  filesystem is case-insensitive).

## Implementation plan

1. **Path abstraction**
   - Add `crates/paths` (`wepics-paths`) with `Backend`, `AppPaths`,
     `resolve_paths`, XDG env handling (absolute-only), Windows Known Folder
     lookup with env fallback, macOS Library paths, and all-in-one/portable
     discovery.
   - Add unit tests for XDG overrides/defaults, legacy fallbacks, portable
     mode, Windows/macOS path fixtures, and future sandbox backends.
2. **Layout split**
   - Split `Layout` into install resources (`bin`, `tools`, `site`) and
     user/system paths (`config`, `data`, `database`, `media`, `site-override`,
     `certificate`, `cache`, `logs`, `run`).
   - Update launcher and server config discovery to the order above.
   - Keep legacy `public/`, `config.toml`, `launcher.toml` at app root,
     `wepics.exe` readable as fallbacks.
3. **Naming and resources**
   - Rename launcher binary to `wepics-launcher` (legacy `wepics` accepted on
     update/uninstall and in all-in-one).
   - Use `site/` (`Site/`) for default web/site resources and
     `<data>/site-override/` (`<data>/SiteOverride/`) for overrides; remove
     `public/` from code, docs and packaging.
   - Rename server config to `server.toml` with legacy `config.toml` fallback.
   - Reserve `.wepics` and `Users` in media paths/indexer/API.
4. **Local-user installer (primary) and system installer**
   - Make `wepics-get` install into the OS user layout by default and support
     system scope; update `wepics setup` to configure paths/integration.
   - Implement Windows shims (`Shims`), Start Menu/Startup shortcuts, Uninstall
     registry entry; Linux `.desktop`/systemd user/autostart; macOS `.app`/
     LaunchAgent/optional `~/bin` links.
   - System layouts for NSIS/MSI/DEB/AppImage/DMG use the same `paths.rs`
     fields, including system PATH `Shims`/`/usr/bin/wepics` and Task
     Scheduler/LaunchDaemon/systemd system units.
   - The all-in-one/portable archives keep lowercase folder names and ship a
     `shims/` directory (`.cmd` wrappers on Windows, relative symlinks on
     Linux/macOS).
5. **Uninstall**
   - Add `wepics-launcher uninstall [--purge]` and register it with each OS
     uninstall mechanism (Windows Apps & Features, Linux package/desktop,
     macOS app/LaunchAgent removal).
   - Remove PATH/shim entries and legacy path references on uninstall; preserve
     data/media by default.
6. **Packaging/CI**
   - Stop shipping `wepics-get.exe` in portable archives/installed folders.
   - Update `cargo packager` binary/resource metadata and release workflow for
     `wepics-launcher`, `site/`, `data/site-override/`, `server.toml` and new
     asset layouts.
   - Update docs (`README.md`, `docs/CONFIGURATION.md`) and add migration notes
     for existing installations.
