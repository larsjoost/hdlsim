library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_wide is
end entity;

architecture sim of abs_wide is
begin
  main : process
    variable s65 : signed(64 downto 0);
    variable r65 : signed(64 downto 0);
    variable s128 : signed(127 downto 0);
    variable r128 : signed(127 downto 0);
  begin
    s65 := x"0FFFFFFFFFFFFFFFE"; r65 := abs s65;
    assert r65 = 2 report "FAIL wide abs low negative" severity failure;
    s65 := x"10000000000000002"; r65 := abs s65;
    assert r65 = 2 report "FAIL wide abs high negative" severity failure;
    s65 := x"18000000000000000"; r65 := abs s65;
    assert r65 = x"08000000000000000" report "FAIL wide abs low minimum" severity failure;
    s65 := x"00000000000000007"; r65 := abs s65;
    assert r65 = 7 report "FAIL wide abs positive" severity failure;
    s128 := x"0000000000000000FFFFFFFFFFFFFFFE"; r128 := abs s128;
    assert r128 = 2 report "FAIL wide abs 128 low negative" severity failure;
    s128 := x"80000000000000000000000000000002"; r128 := abs s128;
    assert r128 = 2 report "FAIL wide abs 128 high negative" severity failure;
    report "PASS abs wide";
    finish;
  end process;
end architecture;
