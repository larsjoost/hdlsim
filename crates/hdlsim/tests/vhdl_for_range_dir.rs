//! Regression test: `for i in v'range loop` must iterate in the declared
//! range direction — `7 downto 0` iterates 7,6,…,0 (descending), `0 to 7`
//! iterates 0,1,…,7 (ascending). The dims store (low, size) without
//! direction; `sig_asc`/`type_asc` carry it and the for-loop lowerer must
//! consult them. Found via corpus_sim: `ghdls_synth_issue1273_tb_assert3`
//! iterated ascending over a `downto` range, firing spurious asserts.

use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

const TB: &str = r#"
use std.textio.all;

entity tb_for_dir is
end entity;

architecture sim of tb_for_dir is
  signal v : bit_vector(7 downto 0);
  signal w : bit_vector(0 to 7);
begin
  process
    variable l : line;
    variable acc : integer := 0;
  begin
    -- descending: 7 downto 0 → sum = 7+6+...+0 = 28
    for i in v'range loop
      acc := acc + i;
    end loop;
    assert acc = 28 report "descending sum wrong: " & integer'image(acc) severity failure;

    -- ascending: 0 to 7 → same sum = 28
    acc := 0;
    for i in w'range loop
      acc := acc + i;
    end loop;
    assert acc = 28 report "ascending sum wrong: " & integer'image(acc) severity failure;

    -- descending order check: first iteration must be 7
    for i in v'range loop
      assert i = 7 report "first descending iter must be 7, got " & integer'image(i) severity failure;
      exit;
    end loop;

    -- ascending order check: first iteration must be 0
    for i in w'range loop
      assert i = 0 report "first ascending iter must be 0, got " & integer'image(i) severity failure;
      exit;
    end loop;

    report "PASS for_range_direction" severity note;
    wait;
  end process;
end architecture;
"#;

#[test]
fn for_loop_over_range_respects_direction() {
    let dir = std::env::temp_dir().join(format!("hdlsim_for_dir_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("tb.vhd");
    std::fs::write(&f, TB).unwrap();
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_for_dir",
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
        stdout.contains("PASS for_range_direction"),
        "{}{}",
        stdout,
        stderr
    );
    assert!(!stderr.contains("error["), "{}", stderr);
}
