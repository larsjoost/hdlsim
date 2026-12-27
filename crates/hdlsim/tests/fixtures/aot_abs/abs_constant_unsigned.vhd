library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_constant_unsigned is
end entity;

architecture sim of abs_constant_unsigned is
begin
  main : process
    variable r8 : unsigned(7 downto 0);
    variable r1 : unsigned(0 downto 0);
    variable r64 : unsigned(63 downto 0);
  begin
    r8 := abs x"FE";
    assert r8 = x"02" report "FAIL unsigned constant 8" severity failure;
    r1 := abs "1";
    assert r1 = "1" report "FAIL unsigned constant 1" severity failure;
    r64 := abs x"FFFFFFFFFFFFFFFE";
    assert r64 = 2 report "FAIL unsigned constant 64" severity failure;
    report "PASS abs constant unsigned";
    finish;
  end process;
end architecture;
