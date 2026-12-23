library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_whole_sensitive_fallback is end entity;
architecture tb of aot_delayed_mem_whole_sensitive_fallback is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
    signal seen : integer := 0;
begin
    process(mem)
    begin
        seen <= seen + 1;
    end process;
    process
    begin
        mem <= transport x"AABBCCDD" after 5 ns;
        wait for 6 ns;
        assert seen = 2 report "FAIL whole memory wakeup" severity failure;
        report "PASS delayed mem whole sensitive fallback";
        finish;
    end process;
end architecture;
