library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_dynamic_transport is end entity;
architecture tb of aot_delayed_dynamic_transport is
    signal s : std_logic := '0';
begin
    process
        variable d : time := 5 ns;
    begin
        s <= transport '1' after d;
        d := 10 ns;
        wait for 6 ns;
        assert s = '1' report "FAIL dynamic transport wake" severity failure;
        s <= transport '1' after 5 ns;
        d := 0 ns;
        s <= transport '0' after d;
        wait for 1 ns;
        assert s = '0' report "FAIL dynamic zero immediate" severity failure;
        wait for 5 ns;
        assert s = '1' report "FAIL dynamic zero future" severity failure;
        report "PASS delayed dynamic transport";
        finish;
    end process;
end architecture;
