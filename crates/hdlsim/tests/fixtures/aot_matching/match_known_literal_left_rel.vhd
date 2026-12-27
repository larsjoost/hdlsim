use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_known_literal_left_rel is end entity;
architecture tb of aot_match_known_literal_left_rel is
begin
    process
        variable a : unsigned(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        assert "0001" ?< a report "FAIL literal-left lt" severity failure;
        assert "00001010" ?<= a report "FAIL literal-left le zero extension" severity failure;
        assert "1011" ?> a report "FAIL literal-left gt" severity failure;
        assert "1010" ?>= a report "FAIL literal-left ge" severity failure;
        assert not ("1011" ?< a) report "FAIL literal-left lt mismatch" severity failure;
        report "PASS match known literal left rel";
        finish;
    end process;
end architecture;
