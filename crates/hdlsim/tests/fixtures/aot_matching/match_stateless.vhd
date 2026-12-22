library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_stateless is end entity;
architecture tb of aot_match_stateless is
    signal a : std_logic_vector(3 downto 0) := "1010";
    signal expected : integer := 1;
begin
    process(a, expected)
    begin
        if expected = 1 then
            assert a ?= "1---" report "FAIL stateless match" severity failure;
        else
            assert not (a ?= "1---") report "FAIL stateless mismatch" severity failure;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        a <= "0010";
        expected <= 2;
        wait for 1 ns;
        report "PASS match stateless";
        finish;
    end process;
end architecture;
