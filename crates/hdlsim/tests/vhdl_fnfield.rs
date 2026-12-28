//! A procedure-local constant initialized by a function call is dynamic:
//! it gets a runtime slot, and a later declarative item selects its
//! fields (`constant k : integer := c_desc.index`). The slot record-type
//! maps used to be installed only by the map pass that runs after the
//! whole declarative part, so at select time the slot carried no record
//! type: the field walk failed and the name fell through to plain-name
//! resolution — E0401 when no other `index`/`bit_position` was in scope,
//! or a silent wrong read when a formal shadowed the field name (the
//! design's `packet_header_pkg` ENCODE: 761 compile errors at census
//! scale, the packet machinery never executing). The lowering now
//! records the record/array/protected type maps at declare time, the
//! moment the slot is created, with the same drop-then-insert id
//! discipline as the pass (`map_slot_records_one`).

use std::path::PathBuf;
use std::process::Command;

fn run_tb(fixture: &str, top: &str) -> (String, String, bool) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    )
}

#[test]
fn proc_local_call_const_field_selects_resolve() {
    let (stdout, stderr, ok) = run_tb("vhdl_fnfield_tb.vhd", "tb_fnfield");
    assert!(ok, "expected exit 0\n{}{}", stdout, stderr);
    // BP/BS/IDX are the record's OWN fields: 1/1/0. Without the fix the
    // select fails and IDX silently reads the `index` formal (0 here —
    // the shadow case), while BP/BS fold to X or error out.
    for line in ["BP=1", "BS=1", "IDX=0"] {
        assert!(
            stdout.contains(line),
            "expected '{line}' in output\n{}{}",
            stdout,
            stderr
        );
    }
    // R1: active and C_INDEX(0) = index(0) -> bit_position = 1.
    // The shadow case reads the formal instead: R1=0.
    assert!(
        stdout.contains("R1=1"),
        "expected 'R1=1' in output\n{}{}",
        stdout,
        stderr
    );
    // R2: the variable form — a record local's field selected by a later
    // declarative constant (bit_position 1 + 10 = 11).
    assert!(
        stdout.contains("R2=11"),
        "expected 'R2=11' in output\n{}{}",
        stdout,
        stderr
    );
    assert!(
        !stdout.contains("BP=x") && !stderr.contains("E0401"),
        "field select degraded to X or E0401\n{}{}",
        stdout,
        stderr
    );
}
