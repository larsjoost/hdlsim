library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_dynamic_basic is end entity;
architecture tb of aot_delayed_dynamic_basic is
    signal s : std_logic := '0';
begin
    process
        variable d : time := 5 ns;
    begin
        s <= transport '1' after d;
        wait for 6 ns;
        assert s = '1' report "FAIL dynamic delay" severity failure;
        report "PASS delayed dynamic basic";
        finish;
    end process;
end architecture;
