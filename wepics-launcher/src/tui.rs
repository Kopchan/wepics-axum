//! Colored clack-style terminal wizard primitives (arrows/space/enter controls).

#[allow(unused_imports)]
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Result, bail};

pub const CANCELLED: &str = "__wepics_cancelled__";

fn disable_mouse_reporting() {
    if std::io::stdout().is_terminal() {
        print!("\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l");
        let _ = io::stdout().flush();
    }
}

pub fn enable_ansi() {
    disable_mouse_reporting();
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{
            ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE,
            SetConsoleMode, SetConsoleOutputCP,
        };
        let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        let mut mode = 0u32;
        if unsafe { GetConsoleMode(handle, &mut mode) } != 0 {
            unsafe { SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) };
        }
        unsafe { SetConsoleOutputCP(65001) };
    }
}

pub fn color_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED
        .get_or_init(|| std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none())
}

fn paint(code: &str, text: impl AsRef<str>) -> String {
    if color_enabled() {
        format!("\x1b[{code}m{}\x1b[0m", text.as_ref())
    } else {
        text.as_ref().to_string()
    }
}

pub fn green(text: impl AsRef<str>) -> String {
    paint("32", text)
}
pub fn blue(text: impl AsRef<str>) -> String {
    paint("94", text)
}
pub fn cyan(text: impl AsRef<str>) -> String {
    paint("36", text)
}
pub fn bold(text: impl AsRef<str>) -> String {
    paint("1", text)
}
pub fn dim(text: impl AsRef<str>) -> String {
    paint("90", text)
}
pub fn yellow(text: impl AsRef<str>) -> String {
    paint("33", text)
}
pub fn red(text: impl AsRef<str>) -> String {
    paint("31", text)
}
pub fn cyan_bold(text: impl AsRef<str>) -> String {
    paint("1;36", text)
}
pub fn gold(text: impl AsRef<str>) -> String {
    paint("38;5;178", text)
}
pub fn gold_bold(text: impl AsRef<str>) -> String {
    paint("1;38;5;178", text)
}
pub fn highlight(text: impl AsRef<str>) -> String {
    if color_enabled() {
        format!("\x1b[48;5;24;97m{}\x1b[K\x1b[0m", text.as_ref())
    } else {
        format!("> {}", text.as_ref())
    }
}

pub fn terminal_width() -> usize {
    if let Ok(value) = std::env::var("COLUMNS")
        && let Ok(width) = value.trim().parse::<usize>()
        && width > 0
    {
        return width;
    }
    #[cfg(unix)]
    {
        let mut size = unsafe { std::mem::zeroed::<libc::winsize>() };
        if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut size) } == 0 && size.ws_col > 0 {
            return size.ws_col as usize;
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{
            CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE,
        };
        let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        let mut info = unsafe { std::mem::zeroed::<CONSOLE_SCREEN_BUFFER_INFO>() };
        if unsafe { GetConsoleScreenBufferInfo(handle, &mut info) } != 0 {
            let width = info.srWindow.Right - info.srWindow.Left + 1;
            if width > 0 {
                return width as usize;
            }
        }
    }
    100
}

fn user_home() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

/// Shortens a path under the current user's home directory to `~` / `~\...`.
pub fn display_path(path: &Path) -> String {
    if let Some(home) = user_home() {
        if path == home {
            return "~".to_string();
        }
        #[cfg(windows)]
        {
            let path_text = path.to_string_lossy();
            let home_text = home.to_string_lossy();
            let home_trimmed = home_text.trim_end_matches(['\\', '/']);
            if path_text.len() > home_trimmed.len() {
                let head = &path_text[..home_trimmed.len()];
                if head.eq_ignore_ascii_case(home_trimmed) {
                    let rest = &path_text[home_trimmed.len()..];
                    if rest.starts_with('\\') || rest.starts_with('/') {
                        return format!("~{}", rest.replace('/', "\\"));
                    }
                }
            }
        }
        if let Ok(rest) = path.strip_prefix(&home) {
            return format!("~/{}", rest.to_string_lossy().replace('\\', "/"));
        }
    }
    path.display().to_string()
}

/// Gray rail bar used by completed actions and info lines.
pub fn bar() -> String {
    dim("│")
}
/// Blue rail bar used while an action is active.
pub fn active_bar() -> String {
    cyan("│")
}

/// `┌  Wepics Get Installer 0.2.1`
pub fn intro(title: &str, version: &str) {
    disable_mouse_reporting();
    println!("{}  {} {}", dim("┌"), bold(title), dim(version));
    println!("{}", bar());
}

/// Final empty line with `└`.
pub fn outro() {
    println!("{}", dim("└"));
}

/// Builds the stage header panel without printing it.
pub fn stage_block(step: u8, total: u8, title: &str, lines: &[&str]) -> String {
    let plain_header = format!("Stage {step}/{total}: {title}");
    let max_body = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let width = (plain_header.chars().count() + 4).max(max_body + 6).max(52);
    let dashes = width.saturating_sub(plain_header.chars().count() + 1);
    let mut out = String::new();
    out.push_str(&format!(
        "Stage {}: {} {}{}\r\n",
        gold(format!("{step}/{total}")),
        cyan_bold(title),
        dim("─".repeat(dashes)),
        dim("╮")
    ));
    for line in lines {
        let pad = width.saturating_sub(3 + line.chars().count() + 1);
        out.push_str(&format!(
            "{}  {}{} {}\r\n",
            dim("│"),
            line,
            " ".repeat(pad),
            dim("│")
        ));
    }
    out.push_str(&format!(
        "{}{}{}\r\n",
        dim("├"),
        dim("─".repeat(width.saturating_sub(1))),
        dim("╯")
    ));
    out.push_str(&format!("{}\r\n", bar()));
    out
}

/// Distinct stage header with `i` in a small panel:
/// `Stage 1/2: Installation setup ─────╮`
pub fn stage(step: u8, total: u8, title: &str, lines: &[&str]) {
    print!("{}", stage_block(step, total, title, lines));
    let _ = io::stdout().flush();
}

/// Completed standalone action or success line: green `◇`.
pub fn done(text: &str) {
    println!("{}  {}", green("◇"), text);
}

pub fn note(text: &str) {
    println!("{}  {}", bar(), text);
}

/// Info callout (`i` blue).
pub fn info(text: &str) {
    println!("{}  {}", blue("i"), bold(text));
    println!("{}", bar());
}

/// Non-blocking warning (`▲` yellow).
pub fn warning(text: &str) {
    println!("{}  {}", yellow("▲"), yellow(text));
}

/// Warning attached to an action, with the message below in yellow.
pub fn action_warning(label: &str, message: &str) {
    println!("{}  {}", yellow("▲"), bold(label));
    println!("{}  {}", bar(), yellow(message));
    println!("{}", bar());
}

/// Blocking error/cancel attached to an action, with the message below in red.
pub fn action_error(label: &str, message: &str) {
    println!("{}  {}", red("■"), bold(label));
    println!("{}  {}", bar(), red(message));
    println!("{}", bar());
}

/// Blocking error/cancel line (`■` red).
pub fn error(text: &str) {
    println!("{}  {}", red("■"), red(text));
    println!("{}", bar());
}

pub fn is_cancelled(err: &anyhow::Error) -> bool {
    err.to_string() == CANCELLED
}

/// Information block with a blue `i`, a gray value line and a spacing bar.
pub fn info_item(title: &str, value: &str) {
    println!("{}  {}", blue("i"), bold(title));
    println!("{}  {}", bar(), dim(value));
    println!("{}", bar());
}

/// Info block with a blue `i` and gray framed body.
pub fn boxed(title: &str, lines: &[String]) {
    println!("{}", bar());
    println!("{}  {}", blue("i"), bold(title));
    for line in lines {
        println!("{}  {}", bar(), line);
    }
    println!("{}", bar());
}

pub struct RawTerminal {
    #[cfg(unix)]
    saved: libc::termios,
    #[cfg(windows)]
    input: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    output: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    input_mode: u32,
    #[cfg(windows)]
    output_mode: u32,
}

impl RawTerminal {
    pub fn enter() -> Result<Self> {
        disable_mouse_reporting();
        #[cfg(unix)]
        {
            let mut termios = unsafe { std::mem::zeroed::<libc::termios>() };
            if unsafe { libc::tcgetattr(0, &mut termios) } != 0 {
                bail!("cannot read terminal settings");
            }
            let saved = termios;
            unsafe { libc::cfmakeraw(&mut termios) };
            if unsafe { libc::tcsetattr(0, libc::TCSANOW, &termios) } != 0 {
                bail!("cannot switch the terminal to raw mode");
            }
            Ok(Self { saved })
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::{
                ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE,
                STD_OUTPUT_HANDLE, SetConsoleMode,
            };
            let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
            let output = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
            let mut input_mode = 0u32;
            let mut output_mode = 0u32;
            if unsafe { GetConsoleMode(input, &mut input_mode) } == 0
                || unsafe { GetConsoleMode(output, &mut output_mode) } == 0
            {
                bail!("cannot read console settings");
            }
            unsafe { SetConsoleMode(input, raw_mode(input_mode)) };
            unsafe { SetConsoleMode(output, output_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) };
            Ok(Self {
                input,
                output,
                input_mode,
                output_mode,
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            bail!("interactive terminal is not supported on this platform")
        }
    }

    pub fn suspend(&self) {
        #[cfg(unix)]
        unsafe {
            libc::tcsetattr(0, libc::TCSANOW, &self.saved);
        }
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Console::SetConsoleMode(self.input, self.input_mode);
            windows_sys::Win32::System::Console::SetConsoleMode(self.output, self.output_mode);
        }
    }

    pub fn resume(&self) {
        #[cfg(unix)]
        {
            let mut termios = self.saved;
            unsafe { libc::cfmakeraw(&mut termios) };
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &termios) };
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::{
                ENABLE_VIRTUAL_TERMINAL_PROCESSING, SetConsoleMode,
            };
            unsafe { SetConsoleMode(self.input, raw_mode(self.input_mode)) };
            unsafe {
                SetConsoleMode(
                    self.output,
                    self.output_mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
                )
            };
        }
    }
}

#[cfg(windows)]
fn raw_mode(input_mode: u32) -> u32 {
    use windows_sys::Win32::System::Console::{
        ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS, ENABLE_LINE_INPUT, ENABLE_MOUSE_INPUT,
        ENABLE_PROCESSED_INPUT, ENABLE_QUICK_EDIT_MODE, ENABLE_VIRTUAL_TERMINAL_INPUT,
        ENABLE_WINDOW_INPUT,
    };
    (input_mode
        & !(ENABLE_ECHO_INPUT
            | ENABLE_LINE_INPUT
            | ENABLE_PROCESSED_INPUT
            | ENABLE_QUICK_EDIT_MODE
            | ENABLE_MOUSE_INPUT
            | ENABLE_WINDOW_INPUT))
        | ENABLE_VIRTUAL_TERMINAL_INPUT
        | ENABLE_EXTENDED_FLAGS
}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        self.suspend();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    CtrlUp,
    CtrlDown,
    Enter,
    Space,
    Escape,
    Backspace,
    Ignored,
    Char(char),
    RawByte(u8),
    CtrlC,
}

#[cfg(unix)]
fn read_byte() -> Option<u8> {
    let mut byte = 0u8;
    let read = unsafe { libc::read(0, (&mut byte as *mut u8).cast::<libc::c_void>(), 1) };
    (read == 1).then_some(byte)
}

#[cfg(windows)]
fn read_byte() -> Option<u8> {
    use windows_sys::Win32::Storage::FileSystem::ReadFile;
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE};
    let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    let mut byte = 0u8;
    let mut read = 0u32;
    let ok = unsafe { ReadFile(handle, &mut byte, 1, &mut read, std::ptr::null_mut()) };
    (ok != 0 && read == 1).then_some(byte)
}

#[cfg(not(any(unix, windows)))]
fn read_byte() -> Option<u8> {
    let mut byte = [0u8; 1];
    match io::stdin().read(&mut byte) {
        Ok(1) => Some(byte[0]),
        _ => None,
    }
}

#[cfg(unix)]
fn input_ready(timeout: Duration) -> bool {
    let mut fd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    unsafe { libc::poll(&mut fd, 1, timeout.as_millis().min(i32::MAX as u128) as i32) > 0 }
}

#[cfg(windows)]
fn input_ready(timeout: Duration) -> bool {
    use windows_sys::Win32::System::Console::{
        GetNumberOfConsoleInputEvents, GetStdHandle, STD_INPUT_HANDLE,
    };
    let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    let started = std::time::Instant::now();
    loop {
        let mut events = 0u32;
        if unsafe { GetNumberOfConsoleInputEvents(handle, &mut events) } != 0 && events > 0 {
            return true;
        }
        if started.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[cfg(not(any(unix, windows)))]
fn input_ready(_timeout: Duration) -> bool {
    true
}

pub fn read_key() -> Option<Key> {
    let byte = read_byte()?;
    Some(match byte {
        3 => Key::CtrlC,
        b'\r' | b'\n' => Key::Enter,
        b' ' => Key::Space,
        127 | 8 => Key::Backspace,
        27 => {
            if !input_ready(Duration::from_millis(30)) {
                return Some(Key::Escape);
            }
            let Some(second) = read_byte() else {
                return Some(Key::Escape);
            };
            if second == b'[' || second == b'O' {
                let mut seq = Vec::new();
                loop {
                    let Some(next) = read_byte() else {
                        return Some(Key::Escape);
                    };
                    seq.push(next);
                    if (0x40..=0x7e).contains(&next) || seq.len() > 32 {
                        break;
                    }
                }
                match seq.as_slice() {
                    [b'A'] => Key::Up,
                    [b'B'] => Key::Down,
                    [b'C'] => Key::Right,
                    [b'D'] => Key::Left,
                    [b'1', b';', b'5', b'A'] => Key::CtrlUp,
                    [b'1', b';', b'5', b'B'] => Key::CtrlDown,
                    _ => Key::Ignored,
                }
            } else {
                Key::Ignored
            }
        }
        other if other < 0x20 => Key::Ignored,
        other if other <= 0x7e => Key::Char(other as char),
        other => Key::RawByte(other),
    })
}

fn clear_block(lines: usize) {
    if lines > 0 {
        print!("\x1b[{lines}A\r\x1b[J");
    }
}

struct CursorGuard;
impl CursorGuard {
    fn hide() -> Self {
        print!("\x1b[?25l");
        let _ = io::stdout().flush();
        Self
    }
}
impl Drop for CursorGuard {
    fn drop(&mut self) {
        print!("\x1b[?25h");
        let _ = io::stdout().flush();
    }
}

fn cancelled(label: &str) -> anyhow::Error {
    action_error(label, "Cancelled.");
    anyhow::anyhow!(CANCELLED)
}

fn completed_block(label: &str, answer_lines: &[String]) {
    println!("{}  {}", green("◇"), bold(label));
    if answer_lines.is_empty() {
        println!("{}", bar());
    } else {
        for line in answer_lines {
            println!("{}  {}", bar(), line);
        }
        println!("{}", bar());
    }
}

pub fn select(label: &str, options: &[String], default: usize) -> Result<usize> {
    let default = default.min(options.len().saturating_sub(1));
    if !crate::ui::interactive() {
        println!("{}  {}", green("◇"), bold(label));
        if let Some(option) = options.get(default) {
            println!("{}  {}", bar(), dim(option));
        }
        println!("{}", bar());
        return Ok(default);
    }
    let raw = RawTerminal::enter()?;
    let _cursor = CursorGuard::hide();
    let mut selected = default;
    let mut drawn = 0usize;
    loop {
        clear_block(drawn);
        let mut block = String::new();
        block.push_str(&format!("{}  {}\r\n", cyan("◆"), bold(label)));
        for (index, option) in options.iter().enumerate() {
            let mark = if index == selected {
                cyan("●")
            } else {
                dim("○")
            };
            let text = if index == selected {
                bold(option)
            } else {
                option.clone()
            };
            block.push_str(&format!("{}  {} {}\r\n", active_bar(), mark, text));
        }
        block.push_str(&format!(
            "{}  {}\r\n",
            active_bar(),
            dim("↑/↓ to navigate • Enter: confirm")
        ));
        block.push_str(&format!("{}\r\n", cyan("└")));
        drawn = options.len() + 3;
        print!("{block}");
        let _ = io::stdout().flush();
        match read_key() {
            Some(Key::Up) => selected = selected.saturating_sub(1),
            Some(Key::Down) => {
                if selected + 1 < options.len() {
                    selected += 1;
                }
            }
            Some(Key::Enter) => break,
            Some(Key::CtrlC) => {
                clear_block(drawn);
                drop(_cursor);
                drop(raw);
                return Err(cancelled(label));
            }
            _ => {}
        }
    }
    clear_block(drawn);
    drop(_cursor);
    drop(raw);
    let chosen = options.get(selected).cloned().unwrap_or_default();
    completed_block(label, &[dim(chosen)]);
    Ok(selected)
}

pub fn confirm(label: &str, default: bool) -> Result<bool> {
    if !crate::ui::interactive() {
        println!("{}  {}", green("◇"), bold(label));
        println!("{}  {}", bar(), dim(if default { "Yes" } else { "No" }));
        println!("{}", bar());
        return Ok(default);
    }
    let raw = RawTerminal::enter()?;
    let _cursor = CursorGuard::hide();
    let mut selected = if default { 0usize } else { 1usize };
    let mut drawn = 0usize;
    loop {
        clear_block(drawn);
        let yes = if selected == 0 {
            format!("{} {}", cyan("●"), bold("Yes"))
        } else {
            format!("{} {}", dim("○"), dim("Yes"))
        };
        let no = if selected == 1 {
            format!("{} {}", cyan("●"), bold("No"))
        } else {
            format!("{} {}", dim("○"), dim("No"))
        };
        let block = format!(
            "{}  {}\r\n{}  {}   {}\r\n{}  {}\r\n{}\r\n",
            cyan("◆"),
            bold(label),
            active_bar(),
            yes,
            no,
            active_bar(),
            dim("←/→ to choose • y/n • Enter: confirm"),
            cyan("└")
        );
        drawn = 4;
        print!("{block}");
        let _ = io::stdout().flush();
        match read_key() {
            Some(Key::Left) | Some(Key::Up) => selected = 0,
            Some(Key::Right) | Some(Key::Down) | Some(Key::Space) => {
                selected = if selected == 0 { 1 } else { 0 }
            }
            Some(Key::Char('y' | 'Y' | 'д' | 'Д')) => {
                selected = 0;
                break;
            }
            Some(Key::Char('n' | 'N' | 'н' | 'Н')) => {
                selected = 1;
                break;
            }
            Some(Key::Enter) => break,
            Some(Key::CtrlC) => {
                clear_block(drawn);
                drop(_cursor);
                drop(raw);
                return Err(cancelled(label));
            }
            _ => {}
        }
    }
    clear_block(drawn);
    drop(_cursor);
    drop(raw);
    let value = selected == 0;
    completed_block(label, &[dim(if value { "Yes" } else { "No" })]);
    Ok(value)
}

pub fn multi_select(label: &str, options: &[String], defaults: &[bool]) -> Result<Vec<bool>> {
    let mut selected = vec![false; options.len()];
    for (index, value) in defaults.iter().enumerate().take(options.len()) {
        selected[index] = *value;
    }
    if !crate::ui::interactive() {
        println!("{}  {}", green("◇"), bold(label));
        let mut any = false;
        for (index, option) in options.iter().enumerate() {
            if selected[index] {
                any = true;
                println!("{}  {}", bar(), dim(format!("• {option}")));
            }
        }
        if !any {
            println!("{}  {}", bar(), dim("(none)"));
        }
        println!("{}", bar());
        return Ok(selected);
    }
    let raw = RawTerminal::enter()?;
    let _cursor = CursorGuard::hide();
    let mut current = 0usize;
    let mut drawn = 0usize;
    loop {
        clear_block(drawn);
        let mut block = String::new();
        block.push_str(&format!("{}  {}\r\n", cyan("◆"), bold(label)));
        for (index, option) in options.iter().enumerate() {
            let cursor = if index == current {
                cyan("❯")
            } else {
                dim(" ")
            };
            let box_mark = if selected[index] {
                green("■")
            } else {
                dim("□")
            };
            let text = if selected[index] {
                bold(option)
            } else {
                dim(option)
            };
            block.push_str(&format!(
                "{}  {} {} {}\r\n",
                active_bar(),
                cursor,
                box_mark,
                text
            ));
        }
        block.push_str(&format!(
            "{}  {}\r\n",
            active_bar(),
            dim("↑/↓ to navigate • Space: select • Enter: confirm")
        ));
        block.push_str(&format!("{}\r\n", cyan("└")));
        drawn = options.len() + 3;
        print!("{block}");
        let _ = io::stdout().flush();
        match read_key() {
            Some(Key::Up) => current = current.saturating_sub(1),
            Some(Key::Down) => {
                if current + 1 < options.len() {
                    current += 1;
                }
            }
            Some(Key::Space) => {
                if let Some(slot) = selected.get_mut(current) {
                    *slot = !*slot;
                }
            }
            Some(Key::Enter) => break,
            Some(Key::CtrlC) => {
                clear_block(drawn);
                drop(_cursor);
                drop(raw);
                return Err(cancelled(label));
            }
            _ => {}
        }
    }
    clear_block(drawn);
    drop(_cursor);
    drop(raw);
    let mut lines = Vec::new();
    for (index, option) in options.iter().enumerate() {
        if selected[index] {
            lines.push(dim(format!("• {option}")));
        }
    }
    if lines.is_empty() {
        lines.push(dim("(none)"));
    }
    completed_block(label, &lines);
    Ok(selected)
}

pub fn input(label: &str, default: &str) -> Result<String> {
    if !crate::ui::interactive() {
        println!("{}  {}", green("◇"), bold(label));
        println!("{}  {}", bar(), dim(default));
        println!("{}", bar());
        return Ok(default.to_string());
    }
    let raw = RawTerminal::enter()?;
    let _cursor = CursorGuard::hide();
    let mut bytes: Vec<u8> = Vec::new();
    let mut drawn = 0usize;
    let value = loop {
        let text = String::from_utf8_lossy(&bytes);
        let shown = if text.is_empty() {
            dim(display_path(Path::new(default)))
        } else {
            bold(text.as_ref())
        };
        clear_block(drawn);
        let block = format!(
            "{}  {}\r\n{}  {}\r\n{}  {}\r\n{}\r\n",
            cyan("◆"),
            bold(label),
            active_bar(),
            shown,
            active_bar(),
            dim("Enter: confirm • Backspace: delete • Ctrl+C: cancel"),
            cyan("└")
        );
        drawn = 4;
        print!("{block}");
        let _ = io::stdout().flush();
        match read_key() {
            Some(Key::Enter) => {
                let text = String::from_utf8_lossy(&bytes).trim().to_string();
                break if text.is_empty() {
                    default.to_string()
                } else {
                    text
                };
            }
            Some(Key::Backspace) => {
                if let Some(ch) = String::from_utf8_lossy(&bytes).chars().next_back() {
                    let len = bytes.len();
                    bytes.truncate(len.saturating_sub(ch.len_utf8()));
                }
            }
            Some(Key::CtrlC) => {
                clear_block(drawn);
                drop(_cursor);
                drop(raw);
                return Err(cancelled(label));
            }
            Some(Key::Char(ch)) => bytes.push(ch as u8),
            Some(Key::RawByte(byte)) => bytes.push(byte),
            _ => {}
        }
    };
    clear_block(drawn);
    drop(_cursor);
    drop(raw);
    completed_block(label, &[dim(&value)]);
    Ok(value)
}
