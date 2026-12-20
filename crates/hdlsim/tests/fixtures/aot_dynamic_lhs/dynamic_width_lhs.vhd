library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity dynamic_width_lhs is
end entity;

architecture tb of dynamic_width_lhs is
    signal data : unsigned(15 downto 0) := x"0000";
begin
    process
        variable i : integer;
        variable j : integer;
        variable nib : unsigned(3 downto 0);
    begin
        i := 7;
        j := 4;
        nib := x"A";
        wait for 1 ns;
        data(i downto j) <= nib;
        wait for 1 ns;
        assert data(7 downto 4) = x"A" report "FAIL variable width write" severity failure;
        finish;
    end process;
end architecture;
