//! A function frame slot must never resolve as a memory-backed flat
//! signal. `eval_idx`'s memory arm (and the bytecode compiler's `IdxMem`
//! dispatch) tested `is_mem[sig]` without first checking whether the id
//! is a frame slot, so a slot whose id collided with a memory's flat id
//! read a foreign memory word instead of slicing the slot's own bits.
//! The collision depends on flat-signal numbering, which differs per
//! compile context — in one design context every element compare inside
//! a saturating-counter function read 91-bit foreign words and the
//! function returned a constant '1' for an all-X input.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn function_frame_slot_element_read_is_not_a_memory_word() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_slotmem_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_slotmem"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PASS: frame slot element reads"),
        "{}",
        stdout
    );
}
