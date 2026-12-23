library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_edge_wide_fallback is end entity;
architecture tb of aot_edge_wide_fallback is
    signal v : unsigned(128 downto 0) := (others => '0');
    signal seen : integer := 0;
begin
    process(v)
    begin
        if v'event then
            seen <= seen + 1;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        v <= (others => '1');
        wait for 1 ns;
        assert seen = 1 report "FAIL wide event" severity failure;
        report "PASS edge wide fallback";
        finish;
    end process;
end architecture;
