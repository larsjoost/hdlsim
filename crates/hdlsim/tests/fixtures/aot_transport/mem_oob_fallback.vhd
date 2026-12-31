library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_oob_fallback is end entity;
architecture tb of aot_delayed_mem_oob_fallback is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
begin
    process
    begin
        assert mem(0) = x"11" and mem(1) = x"22" and mem(2) = x"33" and mem(3) = x"44"
            report "FAIL original memory before growth" severity failure;
        mem(4) <= transport x"AA" after 5 ns;
        wait for 6 ns;
        assert mem(4) = x"AA" report "FAIL out of range memory growth" severity failure;
        assert mem(0) = x"11" and mem(1) = x"22" and mem(2) = x"33" and mem(3) = x"44"
            report "FAIL original memory after growth" severity failure;
        report "PASS delayed mem oob fallback";
        finish;
    end process;
end architecture;
