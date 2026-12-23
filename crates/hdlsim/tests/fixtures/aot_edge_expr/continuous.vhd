library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_edge_cont is end entity;
architecture tb of aot_edge_cont is
    signal a : std_logic := '0';
    signal b : std_logic := '0';
    signal c : std_logic := '0';
    signal seen : integer := 0;
begin
    c <= a and b;
    process(c)
    begin
        if rising_edge(c) and seen < 2 then
            seen <= seen + 1;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        a <= '1';
        b <= '1';
        wait for 1 ns;
        assert seen = 1 report "FAIL continuous rise" severity failure;
        a <= '0';
        wait for 1 ns;
        a <= '1';
        wait for 1 ns;
        assert seen = 2 report "FAIL continuous second rise" severity failure;
        report "PASS edge cont";
        finish;
    end process;
end architecture;
