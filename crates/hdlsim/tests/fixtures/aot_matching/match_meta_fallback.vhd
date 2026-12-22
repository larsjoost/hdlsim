library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_meta_fallback is end entity;
architecture tb of aot_match_meta_fallback is
begin
    process
        variable a : std_logic_vector(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        assert not (a ?= "1X--") report "FAIL metavalue choice" severity failure;
        report "PASS match meta fallback";
        finish;
    end process;
end architecture;
