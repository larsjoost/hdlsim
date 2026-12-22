library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_const_mem is
end entity;

architecture tb of aot_const_mem is
    type byte_arr_t is array (natural range <>) of unsigned(7 downto 0);
    constant c_lut : byte_arr_t(0 to 3) := (x"11", x"22", x"33", x"44");
    signal idx : natural range 0 to 3 := 0;
    signal result : unsigned(7 downto 0);
begin
    result <= c_lut(idx);
    process
    begin
        wait for 1 ns;
        assert result = x"11" report "FAIL idx 0" severity failure;
        idx <= 1;
        wait for 1 ns;
        assert result = x"22" report "FAIL idx 1" severity failure;
        idx <= 2;
        wait for 1 ns;
        assert result = x"33" report "FAIL idx 2" severity failure;
        idx <= 3;
        wait for 1 ns;
        assert result = x"44" report "FAIL idx 3" severity failure;
        report "PASS const array";
        finish;
    end process;
end architecture;
