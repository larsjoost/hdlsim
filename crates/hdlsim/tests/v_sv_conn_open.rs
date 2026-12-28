//! SV instance port connections with an EMPTY actual — `.name ()` — are an
//! explicitly UNCONNECTED port (IEEE 1800-2017 23.3.2.2), while a paren-less
//! `.name` is the same-named shorthand (23.3.2.4), resolved against the
//! enclosing scope's signals (which include the parent's own ports). The
//! vendor XPM xpm_fifo_axis instantiates xpm_fifo_base with `.full ()` /
//! `.full_n ()`.
//!
//! Bug being pinned (found elaborating the vendor XPM xpm_fifo.sv from the
//! memory_component design): hdlsim lowered `.name ()` to the shorthand form
//! (name without actual) and elaboration failed with
//! `shorthand connection '.full' has no signal named 'full'` instead of
//! leaving the port unassociated.
//!
//! Questa 2021.4 ground truth (`vlog -sv` + `vsim -c "run 100ns; quit -f"`,
//! fresh dir): `R1 q4=0001`, `R2 q5=0001`, `DONE`, exit 0, 0 compile errors.
//! hdlsim must match both rows and DONE.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn empty_actual_conns_are_unconnected_not_shorthand() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_conn_open/tb_conn_open.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_conn_open"])
        .arg(&f)
        .arg("--max-time")
        .arg("100ns")
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "`.name ()` must elaborate as an unconnected port; `.name` shorthand must resolve to the parent's own port\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("R1 q4=0001") && stdout.contains("R2 q5=0001") && stdout.contains("DONE"),
        "both parents must bind their named conns and drive q\n{stdout}{stderr}"
    );
}
