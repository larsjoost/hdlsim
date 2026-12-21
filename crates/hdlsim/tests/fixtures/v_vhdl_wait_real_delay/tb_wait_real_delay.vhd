-- Regression fixture v_vhdl_wait_real_delay: a real-valued time literal in
-- `wait for` advances time — `WAIT FOR 1.25 ns` suspends 1_250_000 fs
-- (VHDL LRM 8.1: the delay is a physical value; hdlsim's time base is
-- fs). A fractional delay folding to 0 makes the clock generator loop
-- with zero delay and trips the delta-cycle limit.
--
-- Questa 2021.4 ground truth (vsim -t fs, see v_vhdl_wait_real_delay.rs):
-- posedges at now = 1250000, 3750000, 6250000, 8750000, 11250000 fs.
-- (With Questa's default ns resolution the waits round to 1 ns — a
-- resolution artifact, not a semantic difference.)

library ieee;
use ieee.std_logic_1164.all;

entity fx_rdel is
end entity;

architecture sim of fx_rdel is
  signal tx_clk_i : std_logic := '0';
  signal cnt : integer := 0;
begin

  clk_gen : PROCESS IS
  BEGIN
    tx_clk_i <= '0';
    WAIT FOR 1.25 ns;
    tx_clk_i <= '1';
    WAIT FOR 1.25 ns;
  END PROCESS;

  count_edges : PROCESS (tx_clk_i)
  BEGIN
    if tx_clk_i'event and tx_clk_i = '1' then
      cnt <= cnt + 1;
    end if;
  END PROCESS;

  check : PROCESS (cnt)
  BEGIN
    report "RDEL cnt=" & integer'image(cnt) & " now=" & time'image(now);
  END PROCESS;

end architecture;
