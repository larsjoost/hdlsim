library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_transport_multi_fallback is end entity;
architecture tb of aot_transport_multi_fallback is
    signal s : std_logic := '0';
begin
    process
    begin
        s <= transport '1' after 5 ns;
        wait;
    end process;
    process
    begin
        s <= transport '0' after 10 ns;
        wait;
    end process;
    process
    begin
        wait for 6 ns;
        assert s = '1' report "FAIL first transport driver" severity failure;
        wait for 5 ns;
        assert s = '0' report "FAIL latest transport driver" severity failure;
        report "PASS transport multi fallback";
        finish;
    end process;
end architecture;
