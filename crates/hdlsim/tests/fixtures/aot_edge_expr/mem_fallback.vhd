library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_edge_mem_fallback is end entity;
architecture tb of aot_edge_mem_fallback is
    type word_array is array (0 to 1) of std_logic;
    signal mem : word_array := ('0', '0');
    signal seen : integer := 0;
begin
    process(mem)
    begin
        if mem'event then
            seen <= seen + 1;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        mem <= ('0', '1');
        wait for 1 ns;
        assert seen = 1 report "FAIL memory event" severity failure;
        report "PASS edge mem fallback";
        finish;
    end process;
end architecture;
