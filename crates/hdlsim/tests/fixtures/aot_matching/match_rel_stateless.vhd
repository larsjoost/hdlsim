library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_rel_stateless is end entity;
architecture tb of aot_match_rel_stateless is
    signal a : unsigned(3 downto 0) := "1010";
    signal expected : integer := 1;
begin
    process(a, expected)
    begin
        if expected = 1 then
            assert a ?> "0001" report "FAIL stateless gt" severity failure;
        else
            assert not (a ?> "1011") report "FAIL stateless mismatch" severity failure;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        a <= "0010";
        expected <= 2;
        wait for 1 ns;
        report "PASS match rel stateless";
        finish;
    end process;
end architecture;
