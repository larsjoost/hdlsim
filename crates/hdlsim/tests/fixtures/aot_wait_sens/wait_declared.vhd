library ieee;
use ieee.std_logic_1164.all;
use std.env.all;

entity wait_declared is
end entity;

architecture sim of wait_declared is
  signal clk : bit := '0';
  signal trig : bit := '0';
  signal runs : integer := 0;
begin
  stim : process
  begin
    wait for 10 ns; clk <= '1';
    wait for 5 ns;
    assert runs = 1 report "FAIL parked declared edge" severity failure;
    wait for 5 ns; trig <= '1';
    wait for 5 ns;
    assert runs = 1 report "FAIL first declared park" severity failure;
    wait for 5 ns; clk <= '0'; trig <= '0';
    wait for 5 ns;
    assert runs = 2 report "FAIL declared restart" severity failure;
    wait for 5 ns; trig <= '1';
    wait for 5 ns;
    assert runs = 2 report "FAIL second declared park" severity failure;
    wait for 5 ns; clk <= '1';
    wait for 5 ns;
    assert runs = 3 report "FAIL second declared restart" severity failure;
    wait for 5 ns; clk <= '0'; trig <= '0';
    wait for 5 ns;
    assert runs = 3 report "FAIL false edge restart" severity failure;
    wait for 5 ns;
    report "PASS wait declared sensitivity";
    finish;
  end process;

  main : process(clk)
  begin
    runs <= runs + 1;
    wait until rising_edge(trig);
  end process;
end architecture;
