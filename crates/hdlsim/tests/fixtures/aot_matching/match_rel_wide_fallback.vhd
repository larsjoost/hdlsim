library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_rel_wide_fallback is end entity;
architecture tb of aot_match_rel_wide_fallback is
begin
    process
        variable a : unsigned(64 downto 0);
    begin
        a := (0 => '1', others => '0');
        wait for 1 ns;
        assert a ?> "00000000000000000000000000000000000000000000000000000000000000000" report "FAIL wide choice" severity failure;
        report "PASS match rel wide fallback";
        finish;
    end process;
end architecture;
