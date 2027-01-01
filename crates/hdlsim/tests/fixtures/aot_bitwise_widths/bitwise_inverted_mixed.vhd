library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity bitwise_inverted_mixed is end entity;
architecture tb of bitwise_inverted_mixed is
begin
    process
        variable a : std_ulogic_vector(3 downto 0);
        variable b : std_ulogic_vector(7 downto 0);
        variable y : std_ulogic_vector(7 downto 0);
    begin
        a := x"5";
        b := x"0f";
        y := a nand b;
        assert y ?= x"FA" report "FAIL bitwise inverted nand known" severity failure;
        b := x"ff";
        y := a nand b;
        assert y ?= "XXXX1010" report "FAIL bitwise inverted nand unknown" severity failure;
        b := x"f0";
        y := a nor b;
        assert y ?= x"0A" report "FAIL bitwise inverted nor known" severity failure;
        b := x"00";
        y := a nor b;
        assert y ?= "XXXX1010" report "FAIL bitwise inverted nor unknown" severity failure;
        b := x"ff";
        y := a xnor b;
        assert y ?= "XXXX0101" report "FAIL bitwise inverted xnor" severity failure;
        report "PASS bitwise inverted mixed";
        finish;
    end process;
end architecture;
