library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_dynamic_stateless is end entity;
architecture tb of aot_delayed_dynamic_stateless is
    signal a : std_logic := '0';
    signal b : std_logic := '0';
    signal d : time := 5 ns;
begin
    process(a, d)
    begin
        b <= transport a after d;
    end process;
    process
    begin
        wait for 1 ns;
        a <= '1';
        d <= 7 ns;
        wait for 10 ns;
        assert b = '1' report "FAIL dynamic stateless" severity failure;
        report "PASS delayed dynamic stateless";
        finish;
    end process;
end architecture;
