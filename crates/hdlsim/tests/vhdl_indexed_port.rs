//! Regression test: element-wise port mapping (`i_data(0) => a, i_data(1) => b`)
//! must connect the right array element to the right actual. The lowerer used
//! to strip the index from the formal name, connecting the whole port to the
//! last actual. Found via corpus_sim: ghdl2_gna_issue2955_dir (tb_dir) got s=2
//! instead of 8.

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
package p is
  type sv is array(natural range <>) of signed;
end package;
library ieee; use ieee.std_logic_1164.all; use ieee.numeric_std.all; use work.p.all;

entity dut is
  port (i_data : in  sv(0 to 1);
        o_sum  : out signed(15 downto 0));
end entity;
architecture rtl of dut is
begin
  o_sum <= resize(i_data(0), 16) + resize(i_data(1), 16);
end architecture;

library ieee; use ieee.std_logic_1164.all; use ieee.numeric_std.all; use work.p.all;
entity tb_idx_port is end entity;
architecture sim of tb_idx_port is
  signal a : signed(15 downto 0) := to_signed(3, 16);
  signal b : signed(0 to 15)     := to_signed(5, 16);
  signal s : signed(15 downto 0);
begin
  u : entity work.dut port map (i_data(0) => a, i_data(1) => b, o_sum => s);
  process
  begin
    wait for 1 ns;
    assert s = to_signed(8, 16) report "s=" & integer'image(to_integer(s)) severity failure;
    report "PASS indexed_port s=" & integer'image(to_integer(s)) severity note;
    wait;
  end process;
end architecture;
"#;

#[test]
fn element_wise_port_map_connects_correct_elements() {
    let dir = std::env::temp_dir().join(format!("hdlsim_idx_port_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("tb.vhd");
    std::fs::write(&f, TB).unwrap();
    let out = hdlsim()
        .args([
            "run",
            "--no-aot",
            "--top",
            "tb_idx_port",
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
        stdout.contains("PASS indexed_port s=8"),
        "{}{}",
        stdout,
        stderr
    );
    assert!(!stderr.contains("error["), "{}", stderr);
}
