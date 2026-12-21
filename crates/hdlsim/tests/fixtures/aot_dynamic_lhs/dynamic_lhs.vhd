library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity dynamic_lhs_vhdl is
end entity;

architecture tb of dynamic_lhs_vhdl is
    signal data : unsigned(15 downto 0) := x"0000";
begin
    process
        variable i : integer;
        variable nib : unsigned(3 downto 0);
    begin
        i := 7;
        nib := x"A";
        wait for 1 ns;
        data(i downto i - 3) <= nib;
        wait for 1 ns;
        assert data = x"00A0" report "FAIL dynamic VHDL lhs first" severity failure;
        i := 11;
        nib := x"5";
        wait for 1 ns;
        data(i downto i - 3) <= nib;
        wait for 1 ns;
        assert data = x"05A0" report "FAIL dynamic VHDL lhs second" severity failure;
        i := 15;
        nib := x"F";
        wait for 1 ns;
        data(i downto i - 3) <= nib;
        wait for 1 ns;
        assert data = x"F5A0" report "FAIL dynamic VHDL lhs top" severity failure;
        i := 20;
        nib := x"0";
        wait for 1 ns;
        data(i downto i - 3) <= nib;
        wait for 1 ns;
        assert data = x"F5A0" report "FAIL dynamic VHDL lhs drop" severity failure;
        i := 16;
        wait for 1 ns;
        data(i downto i - 3) <= nib;
        wait for 1 ns;
        assert data = x"15A0" report "FAIL dynamic VHDL lhs partial clamp" severity failure;
        finish;
    end process;
end architecture;
