//! The last transaction scheduled for a signal element in one delta must
//! win — a whole-vector transaction overrides an earlier element one.
//!
//! Rule (IEEE 1076-1993/2008 8.4.1, projected waveforms): all signal
//! assignments in one process execution schedule transactions on the
//! driver; a later transaction replaces the earlier one over the range it
//! covers. After the process suspends, the driver holds one transaction
//! per element — the last one scheduled for that element — and the signal
//! updates once with the surviving value. A whole-vector transaction
//! scheduled after an element transaction therefore overwrites every bit,
//! including the ones the element transaction set.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! R1..R4 all true, 0 errors, exit 0):
//! - R1 (RED): `pa <= "00"; pa(0) <= '1'; pa <= "00";` in one process
//!   execution settles at "01" under hdlsim — the element transaction
//!   survives the later whole-vector transaction that must replace it.
//! - R4 (RED): `pd(0) <= '1'; pd <= "10";` settles at "11" under hdlsim —
//!   same sticky element overlay when the whole-vector transaction comes
//!   after the element transaction.
//! - Controls R2 (element transaction last) and R3 (element over
//!   element) settle correctly under hdlsim: the defect is specifically a
//!   whole-vector transaction failing to override an earlier same-delta
//!   element transaction.
//!
//! hdlsim trace side effect: the superseded intermediate transactions are
//! observable as separate signal events within the delta (--watch shows a
//! 1->0->1 flicker), where the standard's merged projected waveform
//! updates the signal once.
//!
//! Census context: in the sccore unit-test census, tb_exception_register
//! drives one random trigger bit per clock with a whole-vector '0'
//! assignment plus an element assignment, and a final whole-vector '0'
//! assignment lands in the same delta as the last iteration's element
//! assignment. Under hdlsim the element transaction survives, the trigger
//! bit never drops, the DUT's edge detector misses the re-asserted edge
//! after the clear pulse, and the lagged checker mismatches on every
//! post-clear cycle (10 "Exception error" asserts), while the reference
//! simulator runs the same testbench with zero errors.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_vec_txn_order/vec_txn_order.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "vec_txn_order"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn vec_txn_order_last_transaction_wins() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R1: true",
            "a whole-vector transaction scheduled after an element \
             transaction in the same delta must overwrite every bit \
             (last transaction wins)",
        ),
        (
            "R4: true",
            "a whole-vector transaction following an element transaction \
             must overwrite the element-set bit",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "the last transaction scheduled for a signal element must \
             win: {why}\n{}{}",
            stdout,
            stderr
        );
    }
    assert!(
        stdout.contains("VECTXN_DONE"),
        "the fixture must run to completion\n{stdout}{stderr}"
    );
}

#[test]
fn vec_txn_order_controls_pass() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R2: true",
            "an element transaction scheduled last must win (control)",
        ),
        (
            "R3: true",
            "a later element transaction must override an earlier \
             element transaction over the same bit (control)",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "transaction override control must pass: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}
