library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_whole_stateless is end entity;
architecture tb of aot_delayed_mem_whole_stateless is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
    signal flat : unsigned(31 downto 0);
    signal enable : std_ulogic := '0';
begin
    flat <= mem;
    process(enable)
    begin
        if enable = '1' then
            mem <= transport x"CAFEBABE" after 5 ns;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        assert flat = x"11223344" report "FAIL stateless initial" severity failure;
        enable <= '1';
        wait for 1 ns;
        enable <= '0';
        wait for 3 ns;
        assert flat = x"11223344" report "FAIL stateless before wake" severity failure;
        wait for 3 ns;
        assert flat = x"CAFEBABE" report "FAIL stateless after wake" severity failure;
        report "PASS delayed mem whole stateless";
        finish;
    end process;
end architecture;
