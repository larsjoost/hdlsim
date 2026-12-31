library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_mem_restart_fallback is end entity;
architecture tb of aot_delayed_mem_restart_fallback is
    type byte_arr_t is array (0 to 3) of unsigned(7 downto 0);
    signal mem : byte_arr_t := (x"11", x"22", x"33", x"44");
    signal clk : std_logic := '0';
begin
    clk <= not clk after 5 ns;
    process(clk)
        variable i : integer := 1;
    begin
        if rising_edge(clk) then
            mem(i) <= transport x"AA" after 1 ns;
            i := 2;
        end if;
    end process;
    process
    begin
        wait for 27 ns;
        assert mem(1) = x"AA" report "FAIL first dynamic memory index" severity failure;
        assert mem(2) = x"AA" report "FAIL retained dynamic memory index" severity failure;
        report "PASS delayed mem restart fallback";
        finish;
    end process;
end architecture;
