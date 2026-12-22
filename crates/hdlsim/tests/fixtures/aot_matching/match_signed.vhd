library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_match_signed is end entity;
architecture tb of aot_match_signed is
begin
    process
        variable s : signed(3 downto 0);
        variable u : unsigned(3 downto 0);
    begin
        s := "1010";
        u := "1010";
        wait for 1 ns;
        assert s ?= "11111010" report "FAIL signed extension" severity failure;
        assert not (s ?= "00001010") report "FAIL signed zero extension" severity failure;
        assert u ?= "00001010" report "FAIL unsigned extension" severity failure;
        assert not (u ?= "11111010") report "FAIL unsigned sign extension" severity failure;
        report "PASS match signed";
        finish;
    end process;
end architecture;
