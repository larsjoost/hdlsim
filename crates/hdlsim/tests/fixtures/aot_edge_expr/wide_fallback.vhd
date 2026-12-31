library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_edge_wide_fallback is end entity;
architecture tb of aot_edge_wide_fallback is
    signal v : unsigned(128 downto 0) := (others => '0');
    signal w : unsigned(128 downto 0) := (others => '0');
    signal seen : integer := 0;
    signal w_seen : integer := 0;
    signal rises : integer := 0;
    signal falls : integer := 0;
begin
    process(v)
    begin
        if v'event then
            seen <= seen + 1;
        end if;
        if rising_edge(v) then
            rises <= rises + 1;
        end if;
        if falling_edge(v) then
            falls <= falls + 1;
        end if;
    end process;
    process(w)
    begin
        w_seen <= w_seen + 1;
    end process;
    process
    begin
        wait for 1 ns;
        v <= (others => '1');
        w <= (others => '1');
        wait for 1 ns;
        v <= (others => '0');
        wait for 1 ns;
        assert seen = 2 report "FAIL wide event" severity failure;
        assert w_seen = 2 report "FAIL wide sensitivity" severity failure;
        assert rises = 1 report "FAIL wide rising edge" severity failure;
        assert falls = 1 report "FAIL wide falling edge" severity failure;
        report "PASS edge wide fallback";
        finish;
    end process;
end architecture;
