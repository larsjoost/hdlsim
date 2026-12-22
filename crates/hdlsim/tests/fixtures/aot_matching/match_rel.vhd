library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_rel is end entity;
architecture tb of aot_match_rel is
begin
    process
        variable a : unsigned(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        assert a ?> "0001" report "FAIL matching relational" severity failure;
        report "PASS match rel";
        finish;
    end process;
end architecture;
