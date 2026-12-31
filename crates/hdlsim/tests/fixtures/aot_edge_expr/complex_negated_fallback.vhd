library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_edge_complex_negated_fallback is end entity;
architecture tb of aot_edge_complex_negated_fallback is
    signal clk : std_logic := '0';
    signal enable : std_logic := '0';
begin
    process(clk, enable)
    begin
        if not rising_edge(clk and enable) then
            assert false report "FAIL complex operand" severity failure;
        end if;
        if not not rising_edge(clk and enable) then
            assert false report "FAIL double negated operand" severity failure;
        end if;
        if rising_edge(clk or enable) then
            assert false report "FAIL complex or operand" severity failure;
        end if;
        if falling_edge(clk xor enable) then
            assert false report "FAIL complex xor operand" severity failure;
        end if;
    end process;
    process
    begin
        clk <= '1';
        enable <= '1';
        wait for 1 ns;
        report "PASS edge complex negated fallback";
        finish;
    end process;
end architecture;
