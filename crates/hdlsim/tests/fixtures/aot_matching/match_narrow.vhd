library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_narrow is end entity;
architecture tb of aot_match_narrow is
begin
    process
        variable a : std_logic_vector(5 downto 0);
    begin
        a := "000100";
        wait for 1 ns;
        assert not (a ?= "01--") report "FAIL narrow X extension" severity failure;
        assert a ?/= "01--" report "FAIL narrow inequality" severity failure;
        assert a ?= "0001--" report "FAIL same-width positive" severity failure;
        report "PASS match narrow";
        finish;
    end process;
end architecture;
