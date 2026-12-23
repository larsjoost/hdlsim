library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_zero is end entity;
architecture tb of aot_delayed_mem_zero is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
    signal flat : unsigned(31 downto 0);
begin
    flat <= mem;
    process
    begin
        mem(0) <= x"AA" after 0 ns;
        mem(1) <= x"BB" after 0 ns;
        wait for 1 ns;
        assert flat = x"AABB3344" report "FAIL memory zero merge" severity failure;
        mem <= x"00000000";
        mem(2) <= x"CC" after 0 ns;
        wait for 1 ns;
        assert flat = x"0000CC00" report "FAIL memory whole then element" severity failure;
        mem(3) <= x"DD" after 0 ns;
        mem <= x"11111111";
        wait for 1 ns;
        assert flat = x"11111111" report "FAIL memory element then whole" severity failure;
        report "PASS delayed mem zero";
        finish;
    end process;
end architecture;
