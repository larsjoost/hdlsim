library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_edge_blocking is end entity;
architecture tb of aot_edge_blocking is
begin
    process
        variable v : std_logic := '0';
    begin
        v := '1';
        assert rising_edge(v) report "FAIL blocking rise" severity failure;
        v := '0';
        assert falling_edge(v) report "FAIL blocking fall" severity failure;
        report "PASS edge blocking";
        finish;
    end process;
end architecture;
