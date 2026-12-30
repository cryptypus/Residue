//! Structured ANSI-colored live console logger with ring-buffer replay.

use std::{collections::VecDeque, io, sync::{Mutex, OnceLock}};

use residue_platform::console as win;

const MAX_LINES: usize = 2000;

struct State {
    buffer: VecDeque<String>,
    opened_once: bool,
    visible: bool,
    banner: String,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State {
        buffer: VecDeque::with_capacity(256),
        opened_once: false,
        visible: false,
        banner: String::new(),
    }))
}

/// Initializes the console header banner without showing the console window.
pub fn init(version: &str, is_admin: bool, only_tests: bool, data_dir: &str) {
    let mode = if only_tests { "Test build" } else { "Release" };
    let admin = if is_admin { "\x1b[1;32mYes\x1b[0m" } else { "\x1b[1;33mNo\x1b[0m" };
    let pid = std::process::id();
    let banner = format!(
        "\x1b[90m╭──────────────────────────────────────────────────────────────────────────────╮\x1b[0m\r\n\
         \x1b[90m│\x1b[0m  \x1b[1;97m● RESIDUE LIVE CONSOLE\x1b[0m   \x1b[36mv{version}\x1b[0m   \x1b[90mPID\x1b[0m \x1b[97m{pid}\x1b[0m   \x1b[90mAdmin:\x1b[0m {admin}   \x1b[90mMode:\x1b[0m \x1b[97m{mode}\x1b[0m\r\n\
         \x1b[90m│\x1b[0m  \x1b[90mData:\x1b[0m \x1b[37m{data_dir}\x1b[0m\r\n\
         \x1b[90m│\x1b[0m  \x1b[90mHide anytime via Settings → Show console, Ctrl+K, or Right-click menu\x1b[0m\r\n\
         \x1b[90m╰──────────────────────────────────────────────────────────────────────────────╯\x1b[0m\r\n\r\n"
    );
    if let Ok(mut guard) = state().lock() {
        guard.banner = banner;
    }
    log("info", "APP", "Residue started", Some(&format!("v{version} pid={pid} admin={is_admin} mode={mode}")));
}

fn level_badge(level: &str) -> &'static str {
    match level.to_ascii_lowercase().as_str() {
        "ok" => "\x1b[1;32m  OK \x1b[0m",
        "warn" => "\x1b[1;33m WARN\x1b[0m",
        "err" | "error" => "\x1b[1;31m  ERR\x1b[0m",
        "cmd" => "\x1b[1;97m  CMD\x1b[0m",
        "vm" => "\x1b[1;94m   VM\x1b[0m",
        "net" => "\x1b[1;35m  NET\x1b[0m",
        "ui" => "\x1b[36m   UI\x1b[0m",
        _ => "\x1b[1;36m INFO\x1b[0m",
    }
}

fn scope_color(scope: &str) -> &'static str {
    match scope.to_ascii_uppercase().as_str() {
        "SANDBOX" | "VM" => "\x1b[1;34m",
        "FILE" => "\x1b[1;36m",
        "WATCH" => "\x1b[1;32m",
        "REC" => "\x1b[1;35m",
        "APPS" => "\x1b[1;33m",
        "RULES" => "\x1b[33m",
        "WIN" => "\x1b[94m",
        "APP" => "\x1b[1;97m",
        _ => "\x1b[37m",
    }
}

fn format_detail(detail: &str) -> String {
    let mut out = String::with_capacity(detail.len() + 32);
    for (index, token) in detail.split(' ').enumerate() {
        if index > 0 {
            out.push(' ');
        }
        if let Some((key, value)) = token.split_once('=')
            && !key.is_empty()
            && key.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        {
            out.push_str("\x1b[36m");
            out.push_str(key);
            out.push_str("\x1b[90m=\x1b[37m");
            out.push_str(value);
            out.push_str("\x1b[0m");
        } else if token.ends_with("ms") && token[..token.len() - 2].chars().all(|ch| ch.is_ascii_digit()) {
            out.push_str("\x1b[32m");
            out.push_str(token);
            out.push_str("\x1b[0m");
        } else {
            out.push_str("\x1b[90m");
            out.push_str(token);
            out.push_str("\x1b[0m");
        }
    }
    out
}

/// Appends a rich ANSI-formatted log entry to the buffer and writes it live if the console is open.
pub fn log(level: &str, scope: &str, message: &str, detail: Option<&str>) {
    let (h, m, s, ms) = win::local_clock();
    let tag = scope.to_ascii_uppercase();
    let badge = level_badge(level);
    let color = scope_color(&tag);
    let clean_msg: String = message.chars().filter(|ch| !ch.is_control()).take(300).collect();
    let line = match detail.map(str::trim).filter(|text| !text.is_empty()) {
        Some(detail) => {
            let clean_detail: String = detail.chars().filter(|ch| !ch.is_control()).take(500).collect();
            format!("\x1b[90m{h:02}:{m:02}:{s:02}.{ms:03}\x1b[0m {badge} {color}[{tag:<7}]\x1b[0m \x1b[97m{clean_msg}\x1b[0m  {}\r\n", format_detail(&clean_detail))
        }
        None => format!("\x1b[90m{h:02}:{m:02}:{s:02}.{ms:03}\x1b[0m {badge} {color}[{tag:<7}]\x1b[0m \x1b[97m{clean_msg}\x1b[0m\r\n"),
    };
    if let Ok(mut guard) = state().lock() {
        if guard.buffer.len() >= MAX_LINES {
            guard.buffer.pop_front();
        }
        guard.buffer.push_back(line.clone());
        if guard.visible {
            win::write(&line);
        }
    }
}

pub fn is_on() -> bool {
    state().lock().is_ok_and(|guard| guard.visible) && win::is_visible()
}

pub fn set_on(show: bool) -> io::Result<bool> {
    let now = win::set_visible(show)?;
    if let Ok(mut guard) = state().lock() {
        let was_opened = guard.opened_once;
        guard.visible = now;
        if now && !was_opened {
            guard.opened_once = true;
            if !guard.banner.is_empty() {
                win::write(&guard.banner);
            }
            for line in &guard.buffer {
                win::write(line);
            }
        }
    }
    if now {
        log("info", "WIN", "Live console shown", None);
    }
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_highlights_keys_and_durations() {
        let formatted = format_detail("path=C:\\foo.exe 42ms note");
        assert!(formatted.contains("\x1b[36mpath\x1b[90m=\x1b[37mC:\\foo.exe"));
        assert!(formatted.contains("\x1b[32m42ms\x1b[0m"));
    }

    #[test]
    fn buffered_logs_do_not_require_visible_console() {
        log("info", "TEST", "buffer check", Some("key=val"));
        let count = state().lock().map(|guard| guard.buffer.len()).unwrap_or(0);
        assert!(count > 0);
    }
}
