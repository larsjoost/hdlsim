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
    variable b : unsigned(0 downto 0);
    variable rb : unsigned(0 downto 0);
    variable u64 : unsigned(63 downto 0);
    variable r64 : unsigned(63 downto 0);
  begin
    u := x"FE"; r := abs u;
    assert r = x"02" report "FAIL unsigned high" severity failure;
    u := x"80"; r := abs u;
    assert r = x"80" report "FAIL unsigned minimum" severity failure;
    u := x"03"; r := abs u;
    assert r = x"03" report "FAIL unsigned low" severity failure;
    b := "1"; rb := abs b;
    assert rb = "1" report "FAIL unsigned one bit" severity failure;
    u64 := x"FFFFFFFFFFFFFFFE"; r64 := abs u64;
    assert r64 = x"0000000000000002" report "FAIL unsigned 64 high" severity failure;
    u64 := x"8000000000000000"; r64 := abs u64;
    assert r64 = x"8000000000000000" report "FAIL unsigned 64 minimum" severity failure;
    report "PASS abs unsigned";
    finish;
  end process;
end architecture;
