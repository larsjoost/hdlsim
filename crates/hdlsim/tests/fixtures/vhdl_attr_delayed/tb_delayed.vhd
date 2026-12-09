-- Probe: the 'delayed attribute delivers the signal's history; a 2ns
-- delayed clock sees the old value inside the current cycle.
-- Expected: D=1 (clk delayed by 2ns still '1' 1ns into the low phase)
library ieee;
use ieee.std_logic_1164.all;

entity tb_delayed is
end entity;

architecture sim of tb_delayed is
  signal clk : std_logic := '1';
begin
  clkgen : process
  begin
    wait for 3 ns;
    clk <= '0';
    wait for 10 ns;
    clk <= '1';
    wait;
  end process;

  check : process
  begin
    wait for 4 ns;
    report "D=" & std_logic'image(clk'delayed(2 ns));
    wait;
  end process;
end architecture;
