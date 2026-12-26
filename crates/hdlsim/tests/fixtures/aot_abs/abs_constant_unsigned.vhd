library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_constant_unsigned is
end entity;

architecture sim of abs_constant_unsigned is
begin
  main : process
    variable r : unsigned(7 downto 0);
  begin
    r := abs x"FE";
    assert r = x"02" report "FAIL unsigned constant abs" severity failure;
    report "PASS abs constant unsigned fallback";
    finish;
  end process;
end architecture;
