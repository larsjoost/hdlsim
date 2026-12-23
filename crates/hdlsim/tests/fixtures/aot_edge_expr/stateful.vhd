library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_edge_stateful is end entity;
architecture tb of aot_edge_stateful is
    signal clk : std_logic := '0';
    signal enable : std_logic := '0';
    signal seen : integer := 0;
begin
    process
    begin
        wait on clk, enable;
        if rising_edge(clk) and seen < 3 then
            seen <= seen + 1;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        enable <= '1';
        wait for 1 ns;
        clk <= '1';
        wait for 1 ns;
        enable <= '0';
        wait for 1 ns;
        assert seen = 1 report "FAIL stateful stale rise" severity failure;
        clk <= '0';
        wait for 1 ns;
        clk <= '1';
        wait for 1 ns;
        assert seen = 2 report "FAIL stateful second rise" severity failure;
        report "PASS edge stateful";
        finish;
    end process;
end architecture;
