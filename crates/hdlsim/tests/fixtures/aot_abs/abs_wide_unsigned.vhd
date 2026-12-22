library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_wide_unsigned is
end entity;

architecture sim of abs_wide_unsigned is
begin
  main : process
    variable u : unsigned(64 downto 0);
    variable r : unsigned(64 downto 0);
  begin
    u := x"0FFFFFFFFFFFFFFFE";
    r := abs u;
    assert r = 2 report "FAIL wide unsigned abs" severity failure;
    report "PASS abs wide unsigned fallback";
    finish;
  end process;
end architecture;
