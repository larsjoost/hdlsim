library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_match_eq is end entity;
architecture tb of aot_match_eq is
begin
    process
        variable a : std_logic_vector(3 downto 0);
    begin
        a := "1010";
        wait for 1 ns;
        assert a ?= "1---" report "FAIL eq wildcard" severity failure;
        assert not (a ?= "0---") report "FAIL eq mismatch" severity failure;
        assert a ?/= "0---" report "FAIL ne wildcard" severity failure;
        assert not (a ?/= "1---") report "FAIL ne match" severity failure;
        assert a ?= "1010" report "FAIL eq plain" severity failure;
        report "PASS match eq";
        finish;
    end process;
end architecture;
