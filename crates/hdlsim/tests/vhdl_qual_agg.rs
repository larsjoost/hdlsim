//! Regression test: qualified array aggregate with named association
//! `unsigned'(0 => ad)` must produce the value, not X. The lowerer routed
//! aggregates with `=>` to `qualified_record_agg` which only handles Record
//! types; Vector types (unsigned/signed/std_logic_vector) fell through to X.
//! Found via corpus_sim: ghdls_synth_memmux01_tb_memmux05 failed because
//! `to_integer(unsigned'(0 => ad))` returned X.

use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

const TB: &str = r#"
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity tb_qual_agg is
end entity;

architecture sim of tb_qual_agg is
  signal ad : std_logic := '0';
begin
  process
    variable u : unsigned(0 downto 0);
    variable lo : natural;
  begin
    u := unsigned'(0 => ad);
    assert u = "0" report "unsigned'(0=>ad) should be 0, got X" severity failure;

    ad <= '1';
    wait for 1 ns;
    u := unsigned'(0 => ad);
    lo := to_integer(u);
    assert lo = 1 report "unsigned'(0=>ad) with ad=1 should give lo=1, got " & integer'image(lo) severity failure;

    report "PASS qualified aggregate" severity note;
    wait;
  end process;
end architecture;
"#;

#[test]
fn qualified_array_aggregate_named_assoc() {
    let dir = std::env::temp_dir().join(format!("hdlsim_qual_agg_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("tb.vhd");
    std::fs::write(&f, TB).unwrap();
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_qual_agg",
            "--max-time",
            "1us",
        ])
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
        stdout.contains("PASS qualified aggregate"),
        "{}{}",
        stdout,
        stderr
    );
    assert!(!stderr.contains("error["), "{}", stderr);
}
