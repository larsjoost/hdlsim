//! textio READ for a STRING consumes exactly the string's length of
//! characters as-is — no whitespace skipping (numeric reads skip
//! leading whitespace; string reads do not, std.textio).
//!
//! EXPECTED-RED bug spec (Questa 2021.4 ground truth: NS=' hell'): the
//! kernel tokenizes string reads — it skips the space and reads "hello",
//! shifting every subsequent field on the line.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn textio_string_read_consumes_characters_as_is() {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vhdl_textio_string/tb_textio.vhd");
    // The fixture opens its scratch file by a relative name; keep that
    // write out of the repository working tree.
    let cwd = std::env::temp_dir().join(format!("hdlsim_textio_string_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&cwd);
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_textio"])
        .arg(&f)
        .current_dir(&cwd)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let _ = std::fs::remove_dir_all(&cwd);
    // The line is "42 hello"; after reading 42, the next five characters
    // are " hell" (space + "hell").
    assert!(
        stdout.contains(" hell"),
        "the string read must consume the next 5 characters as-is\n{}{}",
        stdout,
        stderr
    );
}
