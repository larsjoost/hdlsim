library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_narrow_fallback is end entity;
architecture tb of aot_match_narrow_fallback is
begin
    process
        variable a : std_logic_vector(5 downto 0);
    begin
        a := "001010";
        wait for 1 ns;
        assert not (a ?= "01--") report "FAIL narrow choice" severity failure;
        report "PASS match narrow fallback";
        finish;
    end process;
end architecture;
