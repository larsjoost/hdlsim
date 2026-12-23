library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_transport_wait_until is end entity;
architecture tb of aot_transport_wait_until is
    signal s : std_logic := '0';
begin
    process
    begin
        s <= transport '1' after 5 ns;
        wait until s = '1';
        report "PASS transport wait until";
        finish;
    end process;
end architecture;
