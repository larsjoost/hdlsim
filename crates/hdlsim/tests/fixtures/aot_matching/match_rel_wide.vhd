library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_rel_wide is end entity;
architecture tb of aot_match_rel_wide is
begin
    process
        variable a : unsigned(64 downto 0);
        variable b : unsigned(127 downto 0);
    begin
        a := (0 => '1', others => '0');
        wait for 1 ns;
        assert a ?> "00000000000000000000000000000000000000000000000000000000000000000" report "FAIL wide choice" severity failure;
        a := (64 => '1', others => '0');
        wait for 1 ns;
        assert not (a ?> "1") report "FAIL 65 high word gt" severity failure;
        assert a ?<= "0" report "FAIL 65 high word le" severity failure;
        a := (64 => '1', 1 => '1', others => '0');
        wait for 1 ns;
        assert a ?> "1" report "FAIL 65 low word gt" severity failure;
        assert not (a ?< "1") report "FAIL 65 low word lt" severity failure;
        b := (127 => '1', others => '0');
        wait for 1 ns;
        assert not (b ?> "1") report "FAIL 128 high word gt" severity failure;
        assert b ?<= "0" report "FAIL 128 high word le" severity failure;
        report "PASS match rel wide";
        finish;
    end process;
end architecture;
