library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_dynamic_fallback is end entity;
architecture tb of aot_delayed_mem_dynamic_fallback is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
begin
    process
        variable i : integer := 1;
    begin
        mem(i) <= transport x"AA" after 5 ns;
        i := 2;
        wait for 6 ns;
        assert mem(1) = x"AA" report "FAIL dynamic memory index" severity failure;
        assert mem(2) = x"33" report "FAIL dynamic memory capture" severity failure;
        report "PASS delayed mem dynamic fallback";
        finish;
    end process;
end architecture;
