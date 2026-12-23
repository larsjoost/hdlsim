library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_element is end entity;
architecture tb of aot_delayed_mem_element is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
    signal flat : unsigned(31 downto 0);
    signal elem : unsigned(7 downto 0);
begin
    flat <= mem;
    elem <= mem(1);
    process
        variable d : time := 5 ns;
        variable v : unsigned(7 downto 0) := x"AA";
    begin
        mem(1) <= transport v after d;
        d := 10 ns;
        v := x"55";
        wait for 6 ns;
        assert flat = x"11AA3344" report "FAIL delayed memory flat" severity failure;
        assert elem = x"AA" report "FAIL delayed memory element" severity failure;
        mem(3) <= transport x"BB" after 5 ns;
        wait for 6 ns;
        assert flat = x"11AA33BB" report "FAIL delayed memory last element" severity failure;
        assert elem = x"AA" report "FAIL delayed memory other element" severity failure;
        report "PASS delayed mem element";
        finish;
    end process;
end architecture;
