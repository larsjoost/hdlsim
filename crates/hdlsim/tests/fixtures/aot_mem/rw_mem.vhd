library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_rw_mem is
end entity;

architecture tb of aot_rw_mem is
    type byte_arr_t is array (natural range <>) of unsigned(7 downto 0);
    signal mem : byte_arr_t(0 to 3) := (x"11", x"22", x"33", x"44");
    signal idx : natural range 0 to 3 := 0;
    signal elem : unsigned(7 downto 0);
    signal flat : unsigned(31 downto 0);
begin
    elem <= mem(idx);
    flat <= mem;
    process
    begin
        wait for 1 ns;
        assert elem = x"11" report "FAIL init elem 0" severity failure;
        assert flat = x"11223344" report "FAIL init flat" severity failure;

        idx <= 1;
        wait for 1 ns;
        assert elem = x"22" report "FAIL init elem 1" severity failure;

        idx <= 2;
        wait for 1 ns;
        assert elem = x"33" report "FAIL init elem 2" severity failure;

        mem(0) <= x"AA";
        wait for 1 ns;
        assert elem = x"33" report "FAIL elem 2 after write" severity failure;
        assert flat = x"AA223344" report "FAIL flat after elem 0 write" severity failure;

        idx <= 0;
        wait for 1 ns;
        assert elem = x"AA" report "FAIL elem 0 after write" severity failure;

        mem(3) <= x"BB";
        wait for 1 ns;
        assert flat = x"AA2233BB" report "FAIL flat after elem 3 write" severity failure;

        mem <= x"DEADBEEF";
        wait for 1 ns;
        assert flat = x"DEADBEEF" report "FAIL flat after whole write" severity failure;

        idx <= 0;
        wait for 1 ns;
        assert elem = x"DE" report "FAIL elem 0 after whole write" severity failure;

        idx <= 3;
        wait for 1 ns;
        assert elem = x"EF" report "FAIL elem 3 after whole write" severity failure;

        report "PASS rw mem";
        finish;
    end process;
end architecture;
