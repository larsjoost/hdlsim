use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_meta_literal_left_fallback is end entity;
architecture tb of aot_match_meta_literal_left_fallback is
begin
    process
        variable a : std_ulogic_vector(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        assert not ("1---" ?= a) report "FAIL meta literal-left equality" severity failure;
        report "PASS match meta literal left fallback";
        finish;
    end process;
end architecture;
