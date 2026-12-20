library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity dynamic_sel_vhdl is
end entity;

architecture tb of dynamic_sel_vhdl is
    signal data : unsigned(15 downto 0) := x"F5C3";
begin
    process
        variable i : integer;
        variable nib : unsigned(3 downto 0);
        variable sum : unsigned(4 downto 0);
    begin
        i := 7;
        wait for 1 ns;
        nib := data(i downto i - 3);
        assert nib = x"C" report "FAIL dynamic VHDL first slice" severity failure;
        i := 11;
        wait for 1 ns;
        nib := data(i downto i - 3);
        assert nib = x"5" report "FAIL dynamic VHDL second slice" severity failure;
        i := 15;
        wait for 1 ns;
        nib := data(i downto i - 3);
        sum := data(i downto i - 3) + to_unsigned(1, 4);
        assert nib = x"F" report "FAIL dynamic VHDL top slice" severity failure;
        assert sum = 0 report "FAIL dynamic VHDL arithmetic width" severity failure;
        i := 16;
        wait for 1 ns;
        nib := data(i downto i - 3);
        assert nib = x"7" report "FAIL dynamic VHDL clamped msb" severity failure;
        i := 20;
        wait for 1 ns;
        nib := data(i downto i - 3);
        assert nib = x"1" report "FAIL dynamic VHDL clamped lsb" severity failure;
        finish;
    end process;
end architecture;
