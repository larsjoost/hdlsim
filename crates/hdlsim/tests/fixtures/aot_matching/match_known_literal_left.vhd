use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_known_literal_left is end entity;
architecture tb of aot_match_known_literal_left is
begin
    process
        variable a : std_ulogic_vector(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        assert "1010" ?= a report "FAIL known literal-left equality" severity failure;
        assert not ("1011" ?= a) report "FAIL known literal-left inequality" severity failure;
        assert "1011" ?/= a report "FAIL known literal-left disequality" severity failure;
        assert not ("1010" ?/= a) report "FAIL known literal-left equal disequality" severity failure;
        report "PASS match known literal left";
        finish;
    end process;
end architecture;
