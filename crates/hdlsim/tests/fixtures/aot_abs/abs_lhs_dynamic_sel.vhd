library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity abs_lhs_dynamic_sel is
end entity;
architecture sim of abs_lhs_dynamic_sel is
  signal data : signed(7 downto 0) := x"00";
begin
  main : process
    variable i : integer;
  begin
    i := -2;
    data(abs(i - 1) downto abs(i)) <= "11";
    wait for 1 ns;
    assert data = x"0C" report "FAIL dynamic abs select" severity failure;
    report "PASS abs lhs dynamic select";
    finish;
  end process;
end architecture;
