library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_rel_meta_fallback is end entity;
architecture tb of aot_match_rel_meta_fallback is
begin
    process
        variable a : unsigned(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        if a ?> "00--" then
            report "FAIL metavalue choice" severity failure;
        end if;
        report "PASS match rel meta fallback";
        finish;
    end process;
end architecture;
