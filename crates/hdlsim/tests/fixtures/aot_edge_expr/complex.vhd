library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_edge_complex is end entity;
architecture tb of aot_edge_complex is
    signal clk : std_logic := '0';
    signal enable : std_logic := '0';
    signal rises : integer := 0;
    signal falls : integer := 0;
    signal events : integer := 0;
begin
    process(clk, enable)
    begin
        if rising_edge(clk) then
            rises <= rises + 1;
        end if;
        if falling_edge(clk) then
            falls <= falls + 1;
        end if;
        if clk'event then
            events <= events + 1;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        enable <= '1';
        wait for 1 ns;
        assert rises = 0 and falls = 0 and events = 0 report "FAIL initial" severity failure;
        clk <= '1';
        wait for 1 ns;
        assert rises = 1 and falls = 0 and events = 1 report "FAIL first rise" severity failure;
        enable <= '0';
        wait for 1 ns;
        assert rises = 1 and falls = 0 and events = 1 report "FAIL stale rise" severity failure;
        clk <= '0';
        wait for 1 ns;
        assert rises = 1 and falls = 1 and events = 2 report "FAIL fall" severity failure;
        clk <= '1';
        wait for 1 ns;
        assert rises = 2 and falls = 1 and events = 3 report "FAIL second rise" severity failure;
        report "PASS edge complex";
        finish;
    end process;
end architecture;
