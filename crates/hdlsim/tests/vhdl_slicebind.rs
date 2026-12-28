//! A slice actual into an overload set must bind by type, not by width.
//! The lowering's call shape binds had no arm for slice actuals, so the
//! bind was omitted and the runtime overload picker had no shape/type
//! mark for the actual — a width-exact integer formal then hijacked a
//! std_ulogic_vector slice actual (the integer overload read the vector's
//! bits as a signed integer). The bind now carries the slice's own index
//! range and the prefix's type mark, so the type-legal overload wins.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn slice_actual_binds_type_legal_overload() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vhdl_slicebind_tb.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_slicebind"])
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
        stdout.contains("f(vector slice)=1"),
        "slice actual must bind the std_ulogic_vector overload: {}{}",
        stdout,
        stderr
    );
    assert!(
        stdout.contains("f(integer)=-1"),
        "the integer overload must stay reachable: {}{}",
        stdout,
        stderr
    );
}
