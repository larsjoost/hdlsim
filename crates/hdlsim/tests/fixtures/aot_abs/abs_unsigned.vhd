library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_unsigned is
end entity;

architecture sim of abs_unsigned is
begin
  main : process
    variable u : unsigned(7 downto 0);
    variable r : unsigned(7 downto 0);
  begin
    u := x"FE"; r := abs u;
    assert r = x"02" report "FAIL unsigned high" severity failure;
    u := x"03"; r := abs u;
    assert r = x"03" report "FAIL unsigned low" severity failure;
    report "PASS abs unsigned fallback";
    finish;
  end process;
end architecture;
