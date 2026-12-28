//! The two help commands (`--help`, `help <cmd>`) and hdlsim's help text:
//! the grouped command list, the flag reference, and the per-command
//! long-form documentation. Pure presentation — every string here is
//! user-facing output pinned by tests (golden/color) and the README.

use super::{Command, COMMANDS};

pub(super) struct Help;

impl Command for Help {
    fn name(&self) -> &'static str {
        "--help"
    }
    fn about(&self) -> &'static str {
        "show this help"
    }
    fn run(&self, _args: &[String]) -> anyhow::Result<i32> {
        print_banner();
        print_command_groups();
        print_common_flags();
        print_global_flags();
        print_env_reference();
        Ok(0)
    }
}

/// Title line plus the two-line usage header.
fn print_banner() {
    println!(
        "hdlsim {} — self-contained VHDL + Verilog simulator",
        env!("CARGO_PKG_VERSION")
    );
    println!("usage: hdlsim <command> [args]");
    println!("       hdlsim help <command>   how to use one command\n");
}

/// Grouped by what you want to do, so the list answers "which
/// command do I use for X?" without reading every entry.
fn print_command_groups() {
    for section in [
        "Simulate & debug:",
        "Check & clean up code:",
        "Generate & document:",
        "Inspect a design:",
        "Project & tooling:",
        "Help & bug reports:",
        "Other commands:",
    ] {
        let title = section.trim_end_matches(':');
        let cmds: Vec<_> = COMMANDS
            .iter()
            .filter(|c| section_of(c.name()) == title)
            .collect();
        if cmds.is_empty() {
            continue;
        }
        println!("{section}");
        for c in cmds {
            println!("  {:<12} {}", c.name(), c.about());
        }
        println!();
    }
}

/// The flags every command accepts (library/config/bundle setup).
fn print_common_flags() {
    println!("common flags: -L name=path   map a logical library to a directory");
    println!("              --config FILE  library config (default: ./hdlsim.ini if present)");
    println!("              -I DIR         add an `include search directory");
    println!("              -S DIR         add DIR to the on-demand project search roots");
    println!("              --progress     show library indexing / resolution / simulation progress on stderr");
    println!(
        "                             plus a compile/elaborate watchdog heartbeat (5 s cadence;"
    );
    println!("                             --progress-sec overrides)");
    println!("              --lib-root DIR treat each subdir of DIR as a library named after it");
    println!(
        "                             (Xilinx auto-detect: HDLSIM_XILINX_LIBS, XILINX_VIVADO,"
    );
    println!("                              XILINX_HLS -> data/vhdl/src)");
    println!("              --bundle FILE  read the whole project from a reproducer .tar");
    println!();
}

/// The flags parsed before the subcommand name (`--color`, `--error-format`)
/// and the issue-reporting flags.
fn print_global_flags() {
    println!("  Global flags (before or after the command):");
    println!("    --color auto|always|never   colorize errors/warnings (default: always =");
    println!("                                 color even when piped; NO_COLOR or --no-color");
    println!("                                 disables; auto = color only on a terminal)");
    println!("    --no-color                   disable color output");
    println!(
        "    --error-format human|json    diagnostics on stderr as rustc-style text (default)"
    );
    println!("                                 or as JSON Lines: one object per diagnostic with");
    println!("                                 code/severity/message and file/line/column/byte");
    println!("                                 offsets (for agents and scripts)");
    println!(
        "    --log-location               prepend src file:line to log lines (from the log facade)"
    );
    println!("                                 so the log call site is greppable in the source");
    println!(
        "    --report \"msg\"             on failure, file a PUBLIC GitHub issue with a reproducer"
    );
    println!(
        "                                 bundle of your sources, uploaded as a gist and linked"
    );
    println!(
        "                                 (uses the gh CLI). A warning is printed up front because"
    );
    println!(
        "                                 the sources become public \u{2014} reduce the failure to a"
    );
    println!(
        "                                 minimal repro from the bundled examples/ first, or use"
    );
    println!(
        "                                 --report-dry-run to preview without uploading (also works"
    );
    println!("                                 without a message)");
    println!();
}

/// Environment variables hdlsim reads, and where the per-run debug knobs live.
fn print_env_reference() {
    println!("  Environment variables:");
    println!("    HDLSIM_STDLIB=DIR           override the built-in std/ieee sources");
    println!("    HDLSIM_XILINX_LIBS=DIR      add DIR/data/vhdl/src to the library search");
    println!("                                (also XILINX_VIVADO, XILINX_HLS)");
    println!(
        "    HDLSIM_ISSUE_REPO=owner/repo  where --report files issues (default larsjoost/hdlsim)"
    );
    println!("    HDLSIM_REPORT_GIST=public   opt in to public gist upload for --report");
    println!("                                (NO_COLOR disables the default colors; an");
    println!("                                explicit --color always overrides it)");
    println!("  Debug and limit options are CLI flags on the commands that use them");
    println!(
        "  (--trace*, --max-*, --progress-sec, --no-cache, --cache-dir, --dump-maps, \
             --dump-consts): run"
    );
    println!("  `hdlsim run --help` for the full list. Environment variables have no");
    println!("  spell check, so per-run debugging knobs are not environment variables.");
}

/// Which task group a command belongs to in the top-level help. Keep in
/// sync with `COMMANDS`: a command missing here falls under "Other
/// commands" (a unit test asserts every command is mapped).
fn section_of(name: &str) -> &'static str {
    match name {
        "run" | "debug" | "do" | "regress" | "wave" | "prove" => "Simulate & debug",
        "check" | "syntax" | "lint" | "analyze" | "fmt" => "Check & clean up code",
        "gen" | "doc" => "Generate & document",
        "ast" | "deps" | "ir" => "Inspect a design",
        "init" | "doctor" | "project" | "lsp" | "completions" => "Project & tooling",
        "help" | "--help" | "explain" | "assist" | "bundle" => "Help & bug reports",
        _ => "Other commands",
    }
}

/// `hdlsim help <command>` — detailed per-command documentation.
pub(super) struct HelpCmd;

impl Command for HelpCmd {
    fn name(&self) -> &'static str {
        "help"
    }
    fn about(&self) -> &'static str {
        "show detailed help for a command: hdlsim help <command>"
    }
    fn run(&self, args: &[String]) -> anyhow::Result<i32> {
        let Some(name) = args.first() else {
            println!("usage: hdlsim help <command>\n");
            return Help.run(&[]);
        };
        let cmd = COMMANDS
            .iter()
            .find(|c| c.name() == name.as_str())
            .ok_or_else(|| anyhow::anyhow!("unknown command '{name}' (try 'hdlsim --help')"))?;
        // The one-liner is printed by clap's flag help below; here only the
        // usage documentation (what/when/how).
        if let Some(long) = command_long_help(cmd.name()) {
            println!("{long}\n");
        }
        println!(
            "\nflags (`hdlsim {} --help` shows the same list):",
            cmd.name()
        );
        cmd.run(&["--help".to_string()])
    }
}

/// Long-form documentation per command, shown by `hdlsim help <cmd>`.
/// Usage only: what the command gets you, when to reach for it, how to
/// call it — not how it is implemented.
const LONG_HELP: &[(&str, &str)] = &[
    (
        "run",
        "Compile the sources and simulate the testbench named by --top until it\n\
         stops or --max-time is reached. This is the everyday command:\n\
         \n\
         \x20   hdlsim run --top tb src/tb.v src/dut.v\n\
         \n\
         Exit codes: 0 = simulation finished clean; a failed assert, report\n\
         severity error, $error/$fatal or a compile error exits 1, so CI and\n\
         scripts can rely on it.\n\
         \n\
         Record waves:\n\
         \x20   --vcd f.vcd / --hwf f.hwf / --fst f.fst   write a wave file\n\
         \x20   --wave f.html                             standalone HTML viewer page\n\
         \x20   --live                                    open the live viewer in a browser (--port N)\n\
         \n\
         Reproducibility and limits:\n\
         \x20   --seed N       same seed = same random stimulus sequence\n\
         \x20   --max-time T   stop after T (10ns, 1us, 10ms); without it the run\n\
         \x20                  goes until no more events are scheduled\n\
         \n\
         Saved state:\n\
         \x20   --checkpoint f   save the simulator state when the run stops\n\
         \x20   --restore f      resume from a saved checkpoint\n\
         \n\
         Coverage:\n\
         \x20   --coverage            collect code coverage, print a report at the end\n\
         \x20   --coverage-out f      write the report to a file instead\n\
         \n\
         Where sources and libraries are found: see `hdlsim help check`.",
    ),
    (
        "check",
        "Compile the files (with their dependencies) and print rustc-style\n\
         errors/warnings. No simulation. Use it to answer \"does this compile?\":\n\
         \n\
         \x20   hdlsim check src/dut.vhd src/tb.vhd\n\
         \n\
         Just edited one file and want a quick syntax look?\n\
         \n\
         \x20   hdlsim check --syntax-only file.vhd\n\
         \n\
         parses only the named files (no dependency compilation, no library\n\
         resolution) and reports lexical/syntax errors in milliseconds. A file\n\
         that references units it does not define still passes; compile-level\n\
         problems need the full check.\n\
         \n\
         check also elaborates every compiled top, so it reports missing\n\
         dependencies even for units nothing instantiates.\n\
         \n\
         Where sources and libraries are found (all commands share this):\n\
         \x20   1. --config FILE, else hdlsim.ini found by walking up from the cwd\n\
         \x20      (written by `hdlsim init`)\n\
         \x20   2. -L name=path logical library mappings\n\
         \x20   3. --lib-root DIR: each subdir becomes a library named after the dir\n\
         \x20      (Xilinx unisim/unimacro/... are auto-detected from\n\
         \x20      HDLSIM_XILINX_LIBS / XILINX_VIVADO / XILINX_HLS)\n\
         \x20   4. -S DIR on-demand search roots\n\
         \x20   5. `work` = the current directory tree\n\
         Units are found by design-unit name across all libraries, first match\n\
         wins. `use lib.all;` compiles every unit of that library.",
    ),
    (
        "wave",
        "Turn a recorded wave file (.hwf or .fst) into a self-contained HTML\n\
         page you can open in any browser (default: next to the input,\n\
         waves.html):\n\
         \n\
         \x20   hdlsim wave waves.hwf\n\
         \x20   hdlsim wave waves.fst -o out.html\n\
         \n\
         Record waves during a run with `hdlsim run --vcd/--hwf/--fst/--wave`.",
    ),
    (
        "ast",
        "Print how hdlsim parses one file: an s-expression tree whose nodes\n\
         carry file:line:col spans. Use it when a diagnostic points somewhere\n\
         odd, or when reporting a parser bug:\n\
         \n\
         \x20   hdlsim ast file.vhd",
    ),
    (
        "init",
        "Set up a project: scan the current tree and write hdlsim.ini, mapping\n\
         each source directory to a logical library. Run it once at the project\n\
         root (or in a fresh checkout):\n\
         \n\
         \x20   hdlsim init [--force] [--progress]\n\
         \n\
         Vendor libraries: --lib-root DIR persists each subdir as a library\n\
         (Xilinx unisim/unimacro/... are auto-detected from HDLSIM_XILINX_LIBS /\n\
         XILINX_VIVADO / XILINX_HLS). Xilinx XPM macros are SystemVerilog-only\n\
         and sit one level down under data/ip/xpm/<family>/hdl (xpm_cdc,\n\
         xpm_fifo, xpm_memory); map them with:\n\
         \n\
         \x20   hdlsim init --lib-root $XILINX_VIVADO/data/vhdl/src --lib-root $XILINX_VIVADO/data/ip/xpm\n\
         \n\
         XPM's interface-typed ports also need the bus definitions\n\
         (busdef = $XILINX_VIVADO/data/rsb/busdef, vivado_interfaces.svh).\n\
         data/vhdl/src/synopsys holds several LRM eras side by side\n\
         (compileToIeee 93-era, compileToIeee_2008, compileToIeee_2019); map\n\
         only the era the design uses - the whole tree pulls in units\n\
         referencing types the built-in ieee does not declare.\n\
         --lib-dir NAME=DIR (or bare DIR) maps exactly one directory as a\n\
         library named NAME (or the dir's last component); explicit entries\n\
         override the same name from the scan or a --lib-root, so\n\
         exact-granularity vendor dirs map in one command:\n\
         \n\
         \x20   hdlsim init --lib-root $XILINX_VIVADO/data/ip/xpm \\\n\
         \x20               --lib-dir busdef=$XILINX_VIVADO/data/rsb/busdef \\\n\
         \x20               --lib-dir synopsys=$XILINX_VIVADO/data/vhdl/src/synopsys/compileToIeee\n\
         \n\
         Afterwards all commands find your libraries through hdlsim.ini.",
    ),
    (
        "project",
        "Export the file list for other tools:\n\
         \n\
         \x20   --format vivado   Tcl script (add_files + vcom/vlog per library dir)\n\
         \x20   --format json     machine-readable manifest of files, libraries, units\n\
         \n\
         \x20   hdlsim project --format vivado --top t --sim-top tb [--out f.tcl] [files]",
    ),
    (
        "prove",
        "Bounded model check: does the DUT stay within its assertions? Explores\n\
         every reachable state up to --bmc N steps and either proves the bound\n\
         or prints a counterexample trace you can open with `hdlsim wave`:\n\
         \n\
         \x20   hdlsim prove --top dut [--bmc N] [files]",
    ),
    (
        "debug",
        "Run a simulation with inspection output instead of just a transcript:\n\
         \n\
         \x20   --dump        print every signal's final value (width, memory, init)\n\
         \x20   --watch sig   print every change of one signal\n\
         \x20   --driver sig  trace what drives one signal\n\
         \x20   --mem name    dump one memory\n\
         \x20   --all         dump everything\n\
         \x20   --max-time T / --seed N   as in run\n\
         \n\
         Use it when a run misbehaves: dump the elaborated design (widths,\n\
         memories, instance tree), watch a suspect signal change by change, or\n\
         inspect a memory at the end. Diagnostics and exit codes are the same\n\
         as run.",
    ),
    (
        "bundle",
        "Pack the sources of a failing design into one .tar others can rerun:\n\
         \n\
         \x20   hdlsim bundle --out repro.tar [--top tb] [files]\n\
         \n\
         Open it anywhere with `--bundle repro.tar` on any command. Prefer a\n\
         minimal reproducer from the bundled examples/ before attaching it to\n\
         an issue — the tar contains your sources.",
    ),
    (
        "regress",
        "Run several testbenches in one go and summarize for CI:\n\
         \n\
         \x20   hdlsim regress tb_a tb_b          the named tops\n\
         \x20   hdlsim regress --list tests.txt   tops from a file (one per line,\n\
         \x20                                     `name=top` renames the case)\n\
         \x20   --junit out.xml                   JUnit XML report for CI systems\n\
         \x20   --max-time T                      bound each testbench\n\
         \x20   --coverage                        per-test coverage, folded into the report\n\
         \n\
         Exit code is non-zero when any testbench fails (assertion/report\n\
         errors, $error/$fatal — same rule as run).",
    ),
    (
        "lsp",
        "Run the language server for editor integration (stdio): live parse\n\
         diagnostics as you type, completion, hover, go-to-definition over the\n\
         project libraries. Editors start it themselves (see README); you\n\
         rarely run this by hand.",
    ),
    (
        "fmt",
        "Format sources:\n\
         \n\
         \x20   hdlsim fmt file.v           print the formatted result\n\
         \x20   hdlsim fmt -w file.v        rewrite the file in place\n\
         \x20   hdlsim fmt --check file.v   exit 1 if it would change (CI gate)",
    ),
    (
        "lint",
        "Flag common mistakes and style issues with stable codes:\n\
         \n\
         \x20   hdlsim lint [files]         report findings\n\
         \x20   hdlsim lint --fix [files]   apply the safe fixes automatically\n\
         \n\
         Exit 1 when any finding remains, so it gates CI. What a code means:\n\
         `hdlsim explain W0502`.",
    ),
    (
        "do",
        "Run a ModelSim-style .do script against a design compiled by\n\
         hdlsim. Supported simulator commands: run [time|-all], restart,\n\
         back [N] (reverse debug — undo the last N run steps), vcd\n\
         dumpfile PATH, examine NAME, seed N, quit:\n\
         \n\
         \x20   hdlsim do script.do --top tb [files]",
    ),
    (
        "deps",
        "List every file the top unit needs, in compile order — the list you\n\
         would pass to a compile step or a build script:\n\
         \n\
         \x20   hdlsim deps [--top tb] [files]\n\
         \x20   hdlsim deps --top tb tb.v --format json   per-file direct deps (tree-ready)",
    ),
    (
        "assist",
        "Describe what you want in plain English; hdlsim proposes the command\n\
         and, with --yes, runs it. Routing is local — your prompt does not\n\
         leave the machine:\n\
         \n\
         \x20   hdlsim assist \"why does tb.v fail\"\n\
         \x20   hdlsim assist --yes \"dump all signals of tb\"",
    ),
    (
        "explain",
        "Explain an error, warning or lint code: what it means, an example,\n\
         and how to fix it.\n\
         \n\
         \x20   hdlsim explain E0301     one code\n\
         \x20   hdlsim explain           list every code",
    ),
    (
        "gen",
        "Write a testbench skeleton for a module: ports copied, one stimulus\n\
         process to fill in.\n\
         \n\
         \x20   hdlsim gen tb --top m [files]                print it\n\
         \x20   hdlsim gen tb --top m -o tb_m.vhd [files]    write it\n\
         \x20   --lang verilog|vhdl                          output language",
    ),
    (
        "analyze",
        "Report wiring problems in a compiled design: signals that are never\n\
         driven (W0501), never read (W0502), and related warnings. Use it\n\
         after wiring a new module to catch dangling logic:\n\
         \n\
         \x20   hdlsim analyze [files]",
    ),
    (
        "doc",
        "Generate cross-linked HTML documentation (entities, packages,\n\
         hierarchy) into html-docs/ (--out DIR changes it):\n\
         \n\
         \x20   hdlsim doc [files]",
    ),
    (
        "doctor",
        "Verify the installation works in this project: stdlib present,\n\
         hdlsim.ini readable, library and include directories existing, cache\n\
         writable. Run it when units or packages cannot be found. Exit code\n\
         reflects the worst finding:\n\
         \n\
         \x20   hdlsim doctor",
    ),
    (
        "completions",
        "Print a shell completion script:\n\
         \n\
         \x20   hdlsim completions bash >> ~/.bashrc\n\
         \n\
         Supported: bash, zsh, fish.",
    ),
    (
        "ir",
        "Dump the elaborated IR of one top as pretty JSON:\n\
         \n\
         \x20   hdlsim ir --top tb file.vhd [--out ir.json]\n\
         \n\
         Signals, processes, continuous assigns, and function bodies —\n\
         the same structures and indices the simulation traces report,\n\
         so a trace like Sig(4635) can be looked up in the dump.",
    ),
    (
        "syntax",
        "Parse-only check of the named files — short for check --syntax-only:\n\
         \n\
         \x20   hdlsim syntax file.vhd [more.vhd ...]\n\
         \n\
         Reports lexical/syntax errors per file; no libraries, no\n\
         compilation, no elaboration. Same output and exit codes as\n\
         `check --syntax-only`.",
    ),
    (
        "help",
        "Show detailed help for a command: hdlsim help <command>.\n\
         With no argument, prints the top-level help.",
    ),
    ("--help", "Top-level help: command list plus the common flags."),
];

/// Detailed long-form documentation for `name`, or `None` for commands
/// without an entry (the unit test pins every registered command).
fn command_long_help(name: &str) -> Option<&'static str> {
    LONG_HELP
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, text)| *text)
}

#[cfg(test)]
mod tests {
    use super::{command_long_help, section_of};
    use crate::commands::{dispatch, COMMANDS};

    #[test]
    fn help_lists_commands() {
        assert_eq!(dispatch(&["--help".to_string()]).unwrap(), 0);
    }

    #[test]
    fn help_command_shows_per_command_docs() {
        assert_eq!(dispatch(&["help".to_string()]).unwrap(), 0);
        assert_eq!(
            dispatch(&["help".to_string(), "init".to_string()]).unwrap(),
            0
        );
        assert!(dispatch(&["help".to_string(), "frobnicate".to_string()]).is_err());
        // Every registered command has long-form docs.
        for c in COMMANDS {
            assert!(
                command_long_help(c.name()).is_some(),
                "missing long help for {}",
                c.name()
            );
            // Grouped top-level help: a command without an explicit section
            // would land under "Other commands", i.e. the mapping was
            // forgotten when the command was registered.
            assert_ne!(
                section_of(c.name()),
                "Other commands",
                "command '{}' has no section in section_of()",
                c.name()
            );
        }
    }
}
