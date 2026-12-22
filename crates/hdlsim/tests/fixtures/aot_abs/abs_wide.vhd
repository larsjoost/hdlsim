library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_wide is
end entity;

architecture sim of abs_wide is
begin
  main : process
    variable s : signed(64 downto 0);
    variable r : signed(64 downto 0);
  begin
    s := x"1FFFFFFFFFFFFFFFE"; r := abs s;
    assert r = 2 report "FAIL wide abs" severity failure;
    report "PASS abs wide fallback";
    finish;
  end process;
end architecture;
