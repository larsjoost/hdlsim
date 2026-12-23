library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_rel_supported is end entity;
architecture tb of aot_match_rel_supported is
begin
    process
        variable a : unsigned(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        assert a ?> "0001" report "FAIL gt" severity failure;
        assert a ?>= "1010" report "FAIL ge" severity failure;
        assert a ?< "1011" report "FAIL lt" severity failure;
        assert a ?<= "1010" report "FAIL le" severity failure;
        assert not (a ?< "0001") report "FAIL lt mismatch" severity failure;
        assert a ?<= "00001010" report "FAIL zero extension" severity failure;
        assert "1010" ?> "0001" report "FAIL literal operands" severity failure;
        report "PASS match rel supported";
        finish;
    end process;
end architecture;
