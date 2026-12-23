library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_reversal is end entity;
architecture tb of aot_delayed_mem_reversal is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
    signal flat : unsigned(31 downto 0);
begin
    flat <= mem;
    process
    begin
        mem(0) <= transport x"AA" after 5 ns;
        mem(0) <= transport x"11" after 5 ns;
        wait for 6 ns;
        assert flat = x"11223344" report "FAIL memory reversal" severity failure;
        report "PASS delayed mem reversal";
        finish;
    end process;
end architecture;
