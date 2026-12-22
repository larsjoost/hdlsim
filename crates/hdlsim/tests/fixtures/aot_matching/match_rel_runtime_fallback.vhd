library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_rel_runtime_fallback is end entity;
architecture tb of aot_match_rel_runtime_fallback is
begin
    process
        variable a : unsigned(3 downto 0);
        variable b : unsigned(3 downto 0);
    begin
        a := "1010";
        b := "0001";
        wait for 1 ns;
        assert a ?> b report "FAIL runtime choice" severity failure;
        report "PASS match rel runtime fallback";
        finish;
    end process;
end architecture;
