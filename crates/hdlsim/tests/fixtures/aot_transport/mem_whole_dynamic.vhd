library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_whole_dynamic is end entity;
architecture tb of aot_delayed_mem_whole_dynamic is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
    signal flat : unsigned(31 downto 0);
begin
    flat <= mem;
    process
        variable d : time := 5 ns;
        variable v : unsigned(31 downto 0) := x"AABBCCDD";
    begin
        mem <= transport v after d;
        d := 10 ns;
        v := x"11223344";
        wait for 6 ns;
        assert flat = x"AABBCCDD" report "FAIL whole capture" severity failure;
        mem <= transport x"11223344" after 5 ns;
        mem(1) <= transport x"EE" after 5 ns;
        wait for 6 ns;
        assert flat = x"11EE3344" report "FAIL whole then element" severity failure;
        mem(2) <= transport x"FF" after 5 ns;
        mem <= transport x"A0B0C0D0" after 5 ns;
        wait for 6 ns;
        assert flat = x"A0B0C0D0" report "FAIL element then whole" severity failure;
        mem <= x"00000000" after 0 ns;
        mem(3) <= x"5A" after 0 ns;
        wait for 1 ns;
        assert flat = x"0000005A" report "FAIL zero whole then element" severity failure;
        mem(0) <= x"FF" after 0 ns;
        mem <= x"12345678" after 0 ns;
        wait for 1 ns;
        assert flat = x"12345678" report "FAIL zero element then whole" severity failure;
        d := 0 ns;
        v := x"87654321";
        mem <= transport v after d;
        d := 5 ns;
        v := x"00000000";
        wait for 1 ns;
        assert flat = x"87654321" report "FAIL dynamic zero capture" severity failure;
        report "PASS delayed mem whole dynamic";
        finish;
    end process;
end architecture;
