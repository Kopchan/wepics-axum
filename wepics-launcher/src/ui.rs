use std::io::{self, IsTerminal, Write};

/// True when the process is connected to an interactive terminal.
pub fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

pub fn warn(message: impl AsRef<str>) {
    eprintln!("warning: {}", message.as_ref());
}

pub fn ask(label: &str, default: &str) -> String {
    if !interactive() {
        return default.to_string();
    }

    if default.is_empty() {
        print!("{label}: ");
    } else {
        print!("{label} [{default}]: ");
    }
    let _ = io::stdout().flush();

    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return default.to_string();
    }
    let value = line.trim();
    if value.is_empty() {
        default.to_string()
    } else {
        value.to_string()
    }
}

pub fn confirm(label: &str, default: bool) -> bool {
    if !interactive() {
        return default;
    }

    let hint = if default { "Y/n" } else { "y/N" };
    loop {
        let value = ask(
            &format!("{label} ({hint})"),
            if default { "y" } else { "n" },
        );
        match value.trim().to_ascii_lowercase().as_str() {
            "y" | "yes" | "д" | "да" => return true,
            "n" | "no" | "н" | "нет" => return false,
            _ => warn("please answer yes or no"),
        }
    }
}

pub fn choose(label: &str, options: &[&str], default: usize) -> usize {
    if !interactive() {
        return default;
    }

    println!("{label}");
    for (index, option) in options.iter().enumerate() {
        let marker = if index == default { "*" } else { " " };
        println!("  {marker} {}) {option}", index + 1);
    }
    loop {
        let value = ask("Choose", &(default + 1).to_string());
        if let Ok(index) = value.trim().parse::<usize>()
            && index >= 1
            && index <= options.len()
        {
            return index - 1;
        }
        warn("enter one of the numbers above");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_interactive_uses_defaults_without_blocking() {
        // Test harnesses normally have no stdin tty, but do not depend on it:
        // the helpers are deterministic when `interactive()` is false and the
        // normal `cargo test` invocation satisfies that on CI.
        if !interactive() {
            assert_eq!(ask("name", "default"), "default");
            assert!(confirm("sure?", true));
            assert_eq!(choose("pick", &["a", "b"], 1), 1);
        }
    }
}
