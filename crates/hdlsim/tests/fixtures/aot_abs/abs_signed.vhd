library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_signed is
end entity;

architecture sim of abs_signed is
begin
  main : process
    variable s : signed(7 downto 0);
    variable r : signed(7 downto 0);
    variable r3 : signed(2 downto 0);
    variable s64 : signed(63 downto 0);
    variable r64 : signed(63 downto 0);
    variable b : signed(0 downto 0);
    variable rb : signed(0 downto 0);
    variable i : integer;
    variable bit_value : std_logic;
  begin
    s := x"FE"; r := abs s;
    assert r = x"02" report "FAIL signed negative" severity failure;
    s := x"80"; r := abs s;
    assert r = x"80" report "FAIL signed minimum" severity failure;
    s := x"7F"; r := abs s;
    assert r = x"7F" report "FAIL signed positive" severity failure;
    s64 := x"FFFFFFFFFFFFFFFE"; r64 := abs s64;
    assert r64 = x"0000000000000002" report "FAIL signed 64 negative" severity failure;
    s64 := x"8000000000000000"; r64 := abs s64;
    assert r64 = x"8000000000000000" report "FAIL signed 64 minimum" severity failure;
    b := "1"; rb := abs b;
    assert rb = "1" report "FAIL signed one bit" severity failure;
    i := -7; i := abs i;
    assert i = 7 report "FAIL integer negative" severity failure;
    i := 7; i := abs i;
    assert i = 7 report "FAIL integer positive" severity failure;
    case i is
      when abs 7 => null;
      when others => assert false report "FAIL positive constant case" severity failure;
    end case;
    case i is
      when abs(-7) => null;
      when others => assert false report "FAIL negative constant case" severity failure;
    end case;
    case i is
      when abs(2 + 5) => null;
      when others => assert false report "FAIL composite constant case" severity failure;
    end case;
    s := x"1C"; r3 := s(abs(-4) downto abs(-2));
    assert r3 = "111" report "FAIL constant select" severity failure;
    s := x"00"; s(abs(-2)) := '1';
    assert s = x"04" report "FAIL constant lhs index" severity failure;
    bit_value := s(abs(-2));
    assert bit_value = '1' report "FAIL constant rhs index" severity failure;
    s := x"04"; i := -2; bit_value := s(abs(i));
    assert bit_value = '1' report "FAIL dynamic rhs index" severity failure;
    report "PASS abs signed";
    finish;
  end process;
end architecture;
