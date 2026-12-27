use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_meta_literal_left_rel_fallback is end entity;
architecture tb of aot_match_meta_literal_left_rel_fallback is
begin
    process
        variable a : unsigned(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        if "10--" ?> a then
            report "FAIL metavalue literal-left relation" severity failure;
        else
            report "META_LEFT_FALSE";
        end if;
        report "PASS match meta literal left rel fallback";
        finish;
    end process;
end architecture;
