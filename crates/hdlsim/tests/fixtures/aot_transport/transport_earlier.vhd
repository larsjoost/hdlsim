library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_transport_earlier is end entity;
architecture tb of aot_delayed_transport_earlier is
    signal s : std_logic := '0';
begin
    process
    begin
        s <= transport '1' after 3 ns;
        s <= transport '0' after 5 ns;
        wait for 4 ns;
        assert s = '1' report "FAIL transport preserved earlier pulse" severity failure;
        wait for 2 ns;
        assert s = '0' report "FAIL transport new transaction" severity failure;
        report "PASS delayed transport earlier";
        finish;
    end process;
end architecture;
