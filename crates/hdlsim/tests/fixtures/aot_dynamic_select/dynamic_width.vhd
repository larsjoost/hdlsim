library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity dynamic_width is
end entity;

architecture tb of dynamic_width is
    signal data : unsigned(15 downto 0) := x"F5C3";
begin
    process
        variable i : integer;
        variable j : integer;
        variable nib : unsigned(15 downto 0);
    begin
        i := 7;
        j := 4;
        wait for 1 ns;
        nib := data(i downto j);
        assert nib(3 downto 0) = x"C" report "FAIL variable width slice" severity failure;
        report "PASS dynamic width";
        finish;
    end process;
end architecture;
