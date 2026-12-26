library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_wide_unsigned is
end entity;

architecture sim of abs_wide_unsigned is
begin
  main : process
    variable u65 : unsigned(64 downto 0);
    variable r65 : unsigned(64 downto 0);
    variable u128 : unsigned(127 downto 0);
    variable r128 : unsigned(127 downto 0);
  begin
    u65 := x"0FFFFFFFFFFFFFFFE"; r65 := abs u65;
    assert r65 = 2 report "FAIL wide unsigned low word" severity failure;
    u65 := x"1FFFFFFFFFFFFFFFE"; r65 := abs u65;
    assert r65 = 2 report "FAIL wide unsigned high" severity failure;
    u65 := x"00000000000000003"; r65 := abs u65;
    assert r65 = 3 report "FAIL wide unsigned positive" severity failure;
    u128 := x"0000000000000000FFFFFFFFFFFFFFFE"; r128 := abs u128;
    assert r128 = 2 report "FAIL wide unsigned 128" severity failure;
    report "PASS abs wide unsigned";
    finish;
  end process;
end architecture;
