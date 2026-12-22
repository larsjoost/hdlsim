library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_literals is end entity;
architecture tb of aot_match_literals is
begin
    process
    begin
        wait for 1 ns;
        assert "10X0" ?= "10X0" report "FAIL literal X equality" severity failure;
        assert not ("10X0" ?= "1010") report "FAIL literal X mismatch" severity failure;
        assert "1010" ?= "1---" report "FAIL literal wildcard" severity failure;
        assert not ("1010" ?/= "1---") report "FAIL literal inequality" severity failure;
        report "PASS match literals";
        finish;
    end process;
end architecture;
