library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_transport_dynamic_fallback is end entity;
architecture tb of aot_transport_dynamic_fallback is
    signal s : std_logic := '0';
begin
    process
        variable d : time := 5 ns;
    begin
        s <= transport '1' after d;
        wait for 6 ns;
        assert s = '1' report "FAIL dynamic delay" severity failure;
        report "PASS transport dynamic fallback";
        finish;
    end process;
end architecture;
