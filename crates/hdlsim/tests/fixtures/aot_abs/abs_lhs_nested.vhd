library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity abs_lhs_nested is
end entity;

architecture sim of abs_lhs_nested is
  signal data : signed(7 downto 0) := x"00";
begin
  main : process
  begin
    data(1 + abs(-2)) <= '1';
    wait for 1 ns;
    assert data = x"08" report "FAIL nested abs lhs" severity failure;
    report "PASS abs lhs nested fallback";
    finish;
  end process;
end architecture;
