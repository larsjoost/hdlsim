//! Regression test: time-typed objects (signals and variables) must store
//! the full 64-bit femtosecond magnitude of `now`. The storage width came
//! from `time` being registered as a 32-bit integer type, so any assigned
//! value past 2^32 fs (~4.3 us) silently lost its upper bits — a timestamp
//! taken at 5 us read back as 0.7 us and every elapsed-time check against
//! it failed forever. Time constants in wait expressions were already
//! 64-bit (vhdl_time_width_tb.vhd covers those).

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn run(top: &str, file: &str) -> (std::process::Output, String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(file);
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", top])
        .arg(&f)
        .output()
        .expect("hdlsim binary runs");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    (out, stdout, stderr)
}

#[test]
fn time_signal_and_variable_store_now_past_32_bits() {
    let (out, stdout, stderr) = run(
        "tb_time_storage_64bit",
        "tests/fixtures/vhdl_time_storage_64bit_tb.vhd",
    );
    assert!(
        out.status.success() && stdout.contains("PASS"),
        "a time object assigned `now` at 5 us must read back exactly 1 us \
         later:\n{}{}",
        stdout,
        stderr
    );
}
