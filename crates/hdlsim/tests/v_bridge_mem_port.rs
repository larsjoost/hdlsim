//! A mem-backed 2-D IN port must be bridge-sized per word, not per total.
//!
//! Rule (IEEE 1076-1993/2008 port semantics): a formal of a 2-D array type
//! associated with an actual of the same type makes the formal's value equal
//! to the actual's value — every element an ordinary composite copy. A
//! function called with the formal as its actual must therefore be able to
//! walk every row and return each element's bit value.
//!
//! Reference = Questa 2021.4 on the same fixture (R0-R4, R6 all true,
//! 0 errors). Under hdlsim before the fix, the hidden IN bridge for a
//! mem-backed 2-D actual was sized with the port's per-word width treated as
//! a total width, so the function's row reads returned zeros.
//!
//! Census context: a multistream arithmetic pipeline stages its samples in a
//! 2-D array (rows of bit-vectors); each stage entity receives the array
//! through an unconstrained 2-D IN port and reads one row per lane through a
//! row-copy function. Under hdlsim the pipeline's outputs stayed 0 while the
//! reference simulator produced the expected stream.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_bridge_mem_port/bridge_mem_port.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--top", "bridge_mem_port_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn bridge_rows_deliver_every_element() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R0=true",
            "a 2-D IN port's row 0 must read back through a row-walking \
             function exactly as driven",
        ),
        (
            "R1=true",
            "a 2-D IN port's row 1 must read back through a row-walking \
             function exactly as driven",
        ),
        (
            "R2=true",
            "a 2-D IN port's row 2 must read back through a row-walking \
             function exactly as driven",
        ),
        (
            "R3=true",
            "a 2-D IN port's row 3 must read back through a row-walking \
             function exactly as driven",
        ),
        (
            "R4=true",
            "a 2-D IN port's row 4 must read back through a row-walking \
             function exactly as driven",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "a mem-backed 2-D IN port must deliver every row to a \
             row-walking function: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("BRIDGE_MEM_PORT_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn bridge_rows_controls_pass() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("R6=true"),
        "a direct 2-D signal row read (control, no port bridge) must be \
         bit-correct\n{stdout}{stderr}"
    );
}
