library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity abs_lhs_wide_fallback is
end entity;
architecture sim of abs_lhs_wide_fallback is
  signal data : signed(7 downto 0) := x"00";
begin
  main : process
    variable i : signed(64 downto 0);
  begin
    i := to_signed(-2, 65);
    data(abs(i)) <= '1';
    wait for 1 ns;
    assert data = x"04" report "FAIL wide abs lhs" severity failure;
    report "PASS abs lhs wide fallback";
    finish;
  end process;
end architecture;
