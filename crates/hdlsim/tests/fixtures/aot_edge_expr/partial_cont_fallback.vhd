library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_edge_partial_cont_fallback is end entity;
architecture tb of aot_edge_partial_cont_fallback is
    signal a : std_logic := '0';
    signal v : unsigned(1 downto 0) := "00";
    signal seen : integer := 0;
begin
    v(0) <= a;
    process(v)
    begin
        if v'event then
            seen <= seen + 1;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        a <= '1';
        wait for 1 ns;
        assert seen = 1 report "FAIL partial continuous write" severity failure;
        report "PASS edge partial cont fallback";
        finish;
    end process;
end architecture;
