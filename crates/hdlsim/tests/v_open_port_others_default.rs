//! An OPEN input port's default value expression must carry the port's own
//! declared width (LRM 1076 6.5.2: the default of an interface object is the
//! value of the expression "of its subtype", so `(OTHERS => '0')` on a
//! (0 TO 0) port is the 1-bit '0'). hdlsim lowers the OTHERS-aggregate
//! standalone to a 31-bit value; the substituted default then widens every
//! consuming expression. In the fpga_main tone bundle the block concat
//! `tag_in & init` became 32 bits with the init bit at index 31 instead of
//! index 1 (`assign#196 ... = "00000000000000000000000000000000u"`), the
//! downstream 2-bit `float_mul.tag_in` association silently truncated it to
//! "00", `phase_increment_init_i` never rose, the phase accumulators never
//! loaded, and 7 of 8 lanes reported `Frequency = x Hz`.
//!
//! others_default_open_tb.vhd mirrors the shape: a defaulted-open vector
//! port concatenated with a driven port inside a block, the concat consumed
//! through a whole-vector 2-bit port association, and a clocked capture.
//! Expected lines are the Questa 2021.4 output for the same design:
//!
//!   open-others-default: captured 01
//!
//! Regressed (default substituted at 31 bits, association truncates):
//!   the capture assert fires with captured 00.
//!
//! Discriminators probed clean under hdlsim (must stay clean after a fix):
//! a scalar default `'0'`, a string-literal default `"0"`, a CONNECTED port
//! with the same OTHERS default, whole associations without defaults, and an
//! explicit-sensitivity process over the same operands.

use std::path::PathBuf;
use std::process::Command;

fn run_probe() -> (String, String, bool) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_open_port_others_default/others_default_open_tb.vhd");
    // Run from the workspace root: keeps the parse cache in one place
    // for all fixture tests.
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "others_default_open_tb"])
        // Bounded run: the tb's std.env.finish ends it at 20 ns; the wall
        // cap only guards against a pathological hang failing the suite.
        .args(["--max-time", "10us", "--max-wall", "60s"])
        .arg(&f)
        .current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .expect("runs");
    // Report notes land on stdout; diagnostics on stderr.
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    )
}

#[test]
fn open_port_others_default_keeps_declared_width() {
    let (stdout, stderr, ok) = run_probe();
    let expected = "open-others-default: captured 01";
    assert!(
        ok && stdout.contains(expected),
        "an open port's OTHERS-aggregate default must substitute at the port's declared \
         width, keeping the concat at 2 bits (init at index 1)\nexpected substring: \
         {expected}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}
