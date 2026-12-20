//! A file referencing an interface defined NOWHERE must fail loudly (IEEE
//! 1800-2017 25.x): its diagnostics reported and its modules registered.
//! The cross-file-interface retry used to give up silently when no file
//! defined the missing interface — the first pass's diagnostics were
//! deferred away and the file's modules were never registered, so the unit
//! vanished from the design and the failure surfaced later as
//! `unknown design unit` at elaboration (the vendor XPM xpm_fifo.sv case:
//! busdef unmapped → silent → `xpm_fifo_axis` unfindable).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn unresolved_interface_fails_loudly_with_diagnostics() {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_sv_iface_unresolved");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .args(["check", "--no-cache"])
        .arg(dir.join("tb_iface_unresolved.sv"))
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !out.status.success(),
        "a file whose interface resolves nowhere must fail, not defer silently\n{stdout}{stderr}"
    );
    assert!(
        stdout.contains("unknown identifier 'tdata'")
            || stderr.contains("unknown identifier 'tdata'"),
        "the unresolved interface's member access must be reported\n{stdout}{stderr}"
    );
    assert!(
        !stdout.contains("unknown design unit") && !stderr.contains("unknown design unit"),
        "the failure must be the compile-time diagnostic, not a missing unit at elaboration\n{stdout}{stderr}"
    );
}
