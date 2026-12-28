//! Binary entry point — all logic lives in the library (`lib.rs`).

/// Minimal stderr logger so the library crates can trace via the `log` facade
/// (e.g. `hdl-wave` write failures, `hdl-sim` live watch echoes, AOT fallback
/// notices). Each line carries the record's level and target module path so a
/// diagnostic can be pinpointed to the code that emitted it. With the global
/// `--log-location` flag, the source file:line of the log call is prepended
/// so the call site is greppable in the hdlsim source.
struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }
    fn log(&self, record: &log::Record<'_>) {
        if hdlsim::commands::log_location() {
            eprintln!(
                "{} {}:{}: {} {}",
                record.level(),
                record.file().unwrap_or("?"),
                record.line().unwrap_or(0),
                record.target(),
                record.args()
            );
        } else {
            eprintln!("{} {}: {}", record.level(), record.target(), record.args());
        }
    }
    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

/// Printed only when hdlsim itself is at fault (internal guard stops,
/// panics, scheduler dumps), so users know how to report the failure: pack
/// a reproducer bundle, then open an issue with the error output. Ordinary
/// diagnostics (compile errors, failed tests, usage errors) end with their
/// own one-line summary — the hint must not fire for a design bug, and it
/// must not suggest `--report` (which uploads sources publicly) for one.
fn report_hint() {
    eprintln!(
        "note: hdlsim {} — to report this, attach a reproducer and open an issue:",
        env!("CARGO_PKG_VERSION")
    );
    eprintln!("        hdlsim bundle --out hdlsim-repro.tar --top <top> [files...]");
    eprintln!("      https://github.com/larsjoost/hdlsim/issues/new");
    eprintln!(
        "        or rerun with `--report \"what went wrong\"` to file the issue automatically"
    );
    eprintln!(
        "        (--report uploads the bundle with your sources publicly \u{2014} see README)"
    );
}

/// Release builds abort on panic, so install a hook that keeps an internal
/// invariant failure greppable and self-locating: a banner, the panic
/// location/message, and a backtrace when `RUST_BACKTRACE` is set.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        eprintln!("hdlsim: internal error (invariant violated)");
        eprintln!("{info}");
        if std::env::var_os("RUST_BACKTRACE").is_some_and(|v| v != "0") {
            eprintln!("{}", std::backtrace::Backtrace::force_capture());
        }
    }));
}

fn main() {
    install_panic_hook();
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);

    let args: Vec<String> = std::env::args().skip(1).collect();
    let (args, color) = hdlsim::commands::apply_global_args(&args);
    if let Some(mode) = color {
        hdl_syntax::diagnostic::set_color_mode(mode);
    }
    // Global `--report <msg>` / `--report-dry-run`: on failure, file a GitHub
    // issue with a reproducer bundle instead of only printing the URL.
    let (args, report) = hdlsim::commands::report::extract_report_args(&args);
    if let Some(req) = &report {
        if !req.dry_run {
            // Warn before running, not only on failure: the bundle carries the
            // user's source files and the issue is public.
            eprintln!(
                "warning: --report uploads a reproducer bundle containing your source files\n\
                 \x20        (as a gist) and files a PUBLIC GitHub issue if this command fails.\n\
                 \x20        Do not use it on code you cannot share \u{2014} reduce the failure to a\n\
                 \x20        minimal reproducer based on the bundled examples first (see the\n\
                 \x20        \"Reporting bugs\" section of the README), or use --report-dry-run to\n\
                 \x20        preview what would be uploaded without uploading."
            );
        }
        // Capture the rendered diagnostics so the filed issue includes the
        // exact error/warning output, not just the reproducer bundle.
        hdl_syntax::diagnostic::set_capture(true);
    }
    match hdlsim::commands::dispatch(&args) {
        Ok(code) => {
            // A testbench `std.env.finish(status)` picks its own exit code —
            // the tb author's verdict, not an hdlsim failure — so the
            // issue-reporting hint and auto-filing do not apply.
            if code != 0 && !hdlsim::commands::design_finish_exit() {
                // The automatic hint fires only for internal tool errors
                // (guard stops, panics): a compile error or failed test is a
                // design bug, not an hdlsim defect, and must not suggest
                // uploading sources publicly. An explicit `--report` flag
                // still files an issue for any failure — the user asked.
                if hdlsim::commands::internal_error_exit() {
                    report_hint();
                }
                if let Some(req) = &report {
                    hdlsim::commands::report::maybe_file_issue(req, &args, code);
                }
            }
            std::process::exit(code)
        }
        Err(e) => {
            // Usage errors (bad flags, unknown commands, missing files) are
            // user errors, not tool defects: no automatic issue-reporting
            // hint. An explicit `--report` still files.
            eprintln!("hdlsim: {:#}", e);
            eprintln!("try 'hdlsim --help'");
            if let Some(req) = &report {
                hdlsim::commands::report::maybe_file_issue(req, &args, 2);
            }
            std::process::exit(2);
        }
    }
}
