//! Terminal color mode: global `--color`/`NO_COLOR` state and ANSI painting.

/// Terminal color mode for diagnostic rendering.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorMode {
    /// Color when stderr is a terminal; disabled by the standard
    /// `NO_COLOR` variable. Selected with `--color auto`.
    Auto,
    Always,
    Never,
}

static COLOR_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(3);

/// Set the global color mode (from the `--color`/`--no-color` CLI flags).
/// An explicitly set mode wins over `NO_COLOR` and tty auto-detection.
pub fn set_color_mode(mode: ColorMode) {
    let v = match mode {
        ColorMode::Auto => 0,
        ColorMode::Always => 1,
        ColorMode::Never => 2,
    };
    COLOR_MODE.store(v, std::sync::atomic::Ordering::Relaxed);
}

pub fn color_mode() -> ColorMode {
    match COLOR_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => ColorMode::Always,
        2 => ColorMode::Never,
        _ => ColorMode::Auto,
    }
}

/// Should diagnostics be colorized right now?
///
/// Colors are on by default — piped/agent-consumed transcripts keep the
/// severity signal too. The default still honors the standard `NO_COLOR`
/// variable; an explicit `--color always` overrides it, `--color never` /
/// `--no-color` turn colors off, and `--color auto` restores tty detection.
pub fn color_enabled() -> bool {
    match COLOR_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => true, // explicit --color always wins over NO_COLOR
        2 => false,
        0 => {
            use std::io::IsTerminal;
            if std::env::var_os("NO_COLOR").is_some() {
                return false;
            }
            std::io::stderr().is_terminal()
        }
        _ => std::env::var_os("NO_COLOR").is_none(), // default: on unless NO_COLOR
    }
}

/// Wrap `s` in an ANSI SGR code when color is on.
pub fn paint(on: bool, code: &str, s: &str) -> String {
    if on {
        format!("\x1b[{}m{}\x1b[0m", code, s)
    } else {
        s.to_string()
    }
}
