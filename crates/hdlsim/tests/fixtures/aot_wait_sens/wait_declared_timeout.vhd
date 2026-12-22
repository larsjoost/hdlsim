library ieee;
use ieee.std_logic_1164.all;
use std.env.all;

entity wait_declared_timeout is
end entity;

architecture sim of wait_declared_timeout is
  signal clk : bit := '0';
  signal trig : bit := '0';
  signal runs : integer := 0;
begin
  stim : process
  begin
    wait for 10 ns; clk <= '1';
    wait for 15 ns;
    assert runs = 1 report "FAIL timeout declared park" severity failure;
    wait for 5 ns; clk <= '0';
    wait for 10 ns; trig <= '1';
    wait for 5 ns;
    assert runs = 2 report "FAIL edge before timeout" severity failure;
    wait for 5 ns; clk <= '1';
    wait for 5 ns;
    assert runs = 3 report "FAIL stale timeout restart" severity failure;
    wait for 5 ns;
    report "PASS wait declared timeout";
    finish;
  end process;

  main : process(clk)
  begin
    runs <= runs + 1;
    wait until trig = '1' for 20 ns;
  end process;
end architecture;
