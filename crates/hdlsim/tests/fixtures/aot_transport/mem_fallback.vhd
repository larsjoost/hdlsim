use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_mem_fallback is end entity;
architecture tb of aot_delayed_mem_fallback is
    type word_array is array (0 to 1) of std_logic;
    signal mem : word_array := ('0', '0');
begin
    process
    begin
        mem(0) <= transport '1' after 5 ns;
        wait for 6 ns;
        assert mem(0) = '1' report "FAIL memory delayed" severity failure;
        report "PASS delayed mem fallback";
        finish;
    end process;
end architecture;
