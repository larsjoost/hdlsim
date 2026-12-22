library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_const_mem_fail is
end entity;

architecture tb of aot_const_mem_fail is
    type byte_arr_t is array (natural range <>) of unsigned(7 downto 0);
    constant c_lut : byte_arr_t(0 to 3) := (x"11", x"22", x"33", x"44");
    signal idx : natural range 0 to 3 := 0;
    signal result : unsigned(7 downto 0);
begin
    result <= c_lut(idx);
    process
    begin
        wait for 1 ns;
        assert result = x"FF" report "FAIL idx 0" severity failure;
        report "PASS should not reach";
        finish;
    end process;
end architecture;
