library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_eq_fallback is end entity;
architecture tb of aot_match_eq_fallback is
begin
    process
        variable a : std_logic_vector(3 downto 0);
        variable b : std_logic_vector(3 downto 0);
    begin
        a := "1010";
        b := "1---";
        wait for 1 ns;
        assert a ?= b report "FAIL runtime choice" severity failure;
        report "PASS match eq fallback";
        finish;
    end process;
end architecture;
