library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_rel_signed is end entity;
architecture tb of aot_match_rel_signed is
begin
    process
        variable s : signed(3 downto 0);
    begin
        s := "1010";
        wait for 1 ns;
        assert not (s ?< "0001") report "FAIL signed lt conversion" severity failure;
        assert s ?> "0001" report "FAIL signed gt conversion" severity failure;
        assert s ?<= "11111010" report "FAIL signed extension le" severity failure;
        assert s ?>= "11111010" report "FAIL signed extension ge" severity failure;
        assert s ?> "00001010" report "FAIL signed zero comparison" severity failure;
        report "PASS match rel signed";
        finish;
    end process;
end architecture;
