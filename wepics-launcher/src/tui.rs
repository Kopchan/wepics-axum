//! Small colored terminal wizard primitives (arrows/space/enter controls).

use std::io::{self, IsTerminal, Read, Write};
use std::sync::OnceLock;

use anyhow::{Result, bail};

pub fn enable_ansi() {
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

pub fn diamond() -> String {
    green("◆")
}
pub fn branch() -> String {
    dim("│")
}

pub fn header(title: &str, subtitle: Option<&str>) {
    println!("{} {}", diamond(), cyan_bold(title));
    if let Some(subtitle) = subtitle {
        println!("{}  {}", branch(), dim(subtitle));
    }
    println!("{}", branch());
}

pub fn done(text: &str) {
    println!("{} {}", diamond(), bold(text));
}

pub fn note(text: &str) {
    println!("{}  {}", branch(), text);
}

pub fn boxed(title: &str, lines: &[String]) {
    let width = lines
        .iter()
        .map(|line| visible_width(line))
        .max()
        .unwrap_or(0)
        .max(visible_width(title))
        .min(80);
    println!("{}", branch());
    println!(
        "{} {} {}",
        diamond(),
        bold(title),
        dim("─".repeat(width.saturating_sub(visible_width(title)) + 2))
    );
    for line in lines {
        println!("{}  {}", branch(), line);
    }
    println!("{}", dim(format!("└{}", "─".repeat(width + 1))));
}

fn visible_width(text: &str) -> usize {
    // Strip basic ANSI sequences so boxes align even with colored values.
    let mut width = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
        } else {
            width += 1;
        }
    }
    width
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
        ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT,
        ENABLE_QUICK_EDIT_MODE, ENABLE_VIRTUAL_TERMINAL_INPUT,
    };
    (input_mode
        & !(ENABLE_ECHO_INPUT
            | ENABLE_LINE_INPUT
            | ENABLE_PROCESSED_INPUT
            | ENABLE_QUICK_EDIT_MODE))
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
    Char(char),
    CtrlC,
}

fn read_byte() -> Option<u8> {
    let mut byte = [0u8; 1];
    match io::stdin().read(&mut byte) {
        Ok(1) => Some(byte[0]),
        _ => None,
    }
}

pub fn read_key() -> Option<Key> {
    let byte = read_byte()?;
    Some(match byte {
        3 => Key::CtrlC,
        b'\r' | b'\n' => Key::Enter,
        b' ' => Key::Space,
        27 => {
            let second = read_byte()?;
            if second == b'[' || second == b'O' {
                let third = read_byte()?;
                if third == b'1' {
                    let _ = read_byte();
                    let _ = read_byte();
                    match read_byte() {
                        Some(b'A') => Key::CtrlUp,
                        Some(b'B') => Key::CtrlDown,
                        _ => Key::Escape,
                    }
                } else {
                    match third {
                        b'A' => Key::Up,
                        b'B' => Key::Down,
                        b'C' => Key::Right,
                        b'D' => Key::Left,
                        _ => Key::Escape,
                    }
                }
            } else {
                Key::Escape
            }
        }
        other => Key::Char(other as char),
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

pub fn select(label: &str, options: &[String], default: usize) -> Result<usize> {
    let default = default.min(options.len().saturating_sub(1));
    if !crate::ui::interactive() {
        println!("{} {}", diamond(), bold(label));
        if let Some(option) = options.get(default) {
            println!("{}  {}", branch(), option);
        }
        return Ok(default);
    }
    let raw = RawTerminal::enter()?;
    let _cursor = CursorGuard::hide();
    let mut selected = default;
    let mut drawn = 0usize;
    loop {
        clear_block(drawn);
        let mut block = String::new();
        block.push_str(&format!("{} {}\r\n", diamond(), bold(label)));
        for (index, option) in options.iter().enumerate() {
            let cursor = if index == selected {
                cyan("❯")
            } else {
                dim(" ")
            };
            let outline = if index == selected { "●" } else { "○" };
            let text = if index == selected {
                cyan_bold(option)
            } else {
                option.clone()
            };
            block.push_str(&format!(
                "{}  {} {} {}\r\n",
                branch(),
                cursor,
                outline,
                text
            ));
        }
        block.push_str(&format!(
            "{}  {}\r\n",
            branch(),
            dim("↑/↓ to navigate • Enter: confirm")
        ));
        drawn = options.len() + 2;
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
            Some(Key::CtrlC) => bail!("cancelled"),
            _ => {}
        }
    }
    clear_block(drawn);
    drop(_cursor);
    drop(raw);
    let chosen = options.get(selected).cloned().unwrap_or_default();
    println!("{} {}", diamond(), bold(label));
    println!("{}  {}", branch(), green(chosen));
    Ok(selected)
}

pub fn confirm(label: &str, default: bool) -> Result<bool> {
    if !crate::ui::interactive() {
        println!("{} {}", diamond(), bold(label));
        println!("{}  {}", branch(), if default { "Yes" } else { "No" });
        return Ok(default);
    }
    let raw = RawTerminal::enter()?;
    let _cursor = CursorGuard::hide();
    let mut selected = if default { 0usize } else { 1usize };
    let mut drawn = 0usize;
    loop {
        clear_block(drawn);
        let yes = if selected == 0 {
            format!("{} {}", cyan_bold("Yes"), dim(" "))
        } else {
            format!("{} ", dim("Yes"))
        };
        let no = if selected == 1 {
            cyan_bold("No")
        } else {
            dim("No")
        };
        let block = format!(
            "{} {}\r\n{}  [ {} ]  [ {} ]\r\n{}  {}\r\n",
            diamond(),
            bold(label),
            branch(),
            yes,
            no,
            branch(),
            dim("←/→ to choose • Enter: confirm")
        );
        drawn = 3;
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
            Some(Key::CtrlC) => bail!("cancelled"),
            _ => {}
        }
    }
    clear_block(drawn);
    drop(_cursor);
    drop(raw);
    let value = selected == 0;
    println!("{} {}", diamond(), bold(label));
    println!(
        "{}  {}",
        branch(),
        if value { green("Yes") } else { yellow("No") }
    );
    Ok(value)
}

pub fn multi_select(label: &str, options: &[String], defaults: &[bool]) -> Result<Vec<bool>> {
    let mut selected = vec![false; options.len()];
    for (index, value) in defaults.iter().enumerate().take(options.len()) {
        selected[index] = *value;
    }
    if !crate::ui::interactive() {
        println!("{} {}", diamond(), bold(label));
        for (index, option) in options.iter().enumerate() {
            if selected[index] {
                println!("{}  {}", branch(), green(format!("• {option}")));
            }
        }
        return Ok(selected);
    }
    let raw = RawTerminal::enter()?;
    let _cursor = CursorGuard::hide();
    let mut current = 0usize;
    let mut drawn = 0usize;
    loop {
        clear_block(drawn);
        let mut block = String::new();
        block.push_str(&format!("{} {}\r\n", diamond(), bold(label)));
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
                option.clone()
            } else {
                dim(option)
            };
            block.push_str(&format!(
                "{}  {} {} {}\r\n",
                branch(),
                cursor,
                box_mark,
                text
            ));
        }
        block.push_str(&format!(
            "{}  {}\r\n",
            branch(),
            dim("↑/↓ to navigate • Space: select • Enter: confirm")
        ));
        drawn = options.len() + 2;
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
            Some(Key::CtrlC) => bail!("cancelled"),
            _ => {}
        }
    }
    clear_block(drawn);
    drop(_cursor);
    drop(raw);
    println!("{} {}", diamond(), bold(label));
    let any = selected.iter().any(|value| *value);
    if !any {
        println!("{}  {}", branch(), dim("(none)"));
    } else {
        for (index, option) in options.iter().enumerate() {
            if selected[index] {
                println!("{}  {}", branch(), green(format!("• {option}")));
            }
        }
    }
    Ok(selected)
}

pub fn input(label: &str, default: &str) -> Result<String> {
    if !crate::ui::interactive() {
        println!("{} {}", diamond(), bold(label));
        println!("{}  {}", branch(), green(default));
        return Ok(default.to_string());
    }
    println!("{} {}", diamond(), bold(label));
    if default.is_empty() {
        print!("{}  ", branch());
    } else {
        print!("{}  [{}]: ", branch(), dim(default));
    }
    let _ = io::stdout().flush();
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let value = line.trim();
    let value = if value.is_empty() { default } else { value };
    Ok(value.to_string())
}
