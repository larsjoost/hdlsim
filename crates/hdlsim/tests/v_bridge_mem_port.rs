//! An element-select actual for a mem-backed 2-D IN port must bridge whole.
//!
//! Rule (IEEE 1076-1993/2008 port semantics): a formal of a 2-D array type
//! associated with an element of an array-of-matrices signal carries that
//! element's value into the child — every element an ordinary composite
//! copy. A function inside the child that walks the formal row by row must
//! read every bit of the driving element.
//!
//! Reference = Questa 2021.4 on the same fixture (E0-E4, D0-D4 all true,
//! 0 errors). Under hdlsim before the fix, the hidden IN bridge for a
//! mem-backed 2-D actual was sized with the port's per-word width treated
//! as a total width; with an element-select actual the bridge's word size
//! came out garbage, so the child's row reads returned bits from the wrong
//! rows. The control feeds the same child from a plain 2-D signal.
//!
//! Census context: a multistream arithmetic pipeline stages its frames in
//! an array-of-matrices and maps each frame to a stage entity's 2-D IN
//! port by element select; under hdlsim the pipeline's outputs stayed 0
//! while the reference simulator produced the expected stream.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_bridge_mem_port/bridge_mem_port.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "bridge_elem_port_probe"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn element_actual_bridge_delivers_every_row() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "E0=true",
            "row 0 through an element-select actual must read back exactly \
             as driven",
        ),
        (
            "E1=true",
            "row 1 through an element-select actual must read back exactly \
             as driven",
        ),
        (
            "E2=true",
            "row 2 through an element-select actual must read back exactly \
             as driven",
        ),
        (
            "E3=true",
            "row 3 through an element-select actual must read back exactly \
             as driven",
        ),
        (
            "E4=true",
            "row 4 through an element-select actual must read back exactly \
             as driven",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "a mem-backed 2-D IN port fed by an element-select actual must \
             deliver every row to the child: {why}\n{}{}",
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
fn plain_actual_bridge_control_passes() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "D0=true",
            "control: row 0 through a plain 2-D actual must read back \
             exactly as driven",
        ),
        (
            "D1=true",
            "control: row 1 through a plain 2-D actual must read back \
             exactly as driven",
        ),
        (
            "D2=true",
            "control: row 2 through a plain 2-D actual must read back \
             exactly as driven",
        ),
        (
            "D3=true",
            "control: row 3 through a plain 2-D actual must read back \
             exactly as driven",
        ),
        (
            "D4=true",
            "control: row 4 through a plain 2-D actual must read back \
             exactly as driven",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "the plain-actual control must keep passing: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}
