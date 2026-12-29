library ieee;
use ieee.std_logic_1164.all;
use std.env.all;

entity aot_4state_edge_noinit is end entity;

architecture tb of aot_4state_edge_noinit is
    signal clk : std_logic;
    signal count : natural := 0;
begin
    process
    begin
        clk <= '1';
        wait for 1 ns;
        clk <= '0';
        wait for 1 ns;
        clk <= '1';
        wait for 1 ns;
        -- Note-severity asserts reveal the edge count in the output
        -- without failing the run: the printed message names the count.
        -- Interpreter and --aot-4state count 1 edge (the U->1 first
        -- toggle is not a rising edge); 2-state AOT counts 2 (spurious
        -- edge from the zero-initialized prev value).
        assert count /= 1 report "COUNT-IS-1" severity note;
        assert count /= 2 report "COUNT-IS-2" severity note;
        report "PASS 4state edge noinit";
        finish;
    end process;
    process(clk)
    begin
        if rising_edge(clk) then
            count <= count + 1;
        end if;
    end process;
end architecture;
