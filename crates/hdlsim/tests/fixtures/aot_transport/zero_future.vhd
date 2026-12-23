library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_transport_zero_future is end entity;
architecture tb of aot_transport_zero_future is
    signal s : std_logic := '0';
begin
    process
    begin
        s <= transport '1' after 5 ns;
        s <= transport '0' after 0 ns;
        wait for 1 ns;
        assert s = '0' report "FAIL zero immediate" severity failure;
        wait for 5 ns;
        assert s = '1' report "FAIL zero canceled future" severity failure;
        s <= transport '1' after 5 ns;
        s <= transport '0' after 5 ns;
        wait for 6 ns;
        assert s = '0' report "FAIL same-time cancellation" severity failure;
        report "PASS transport zero future";
        finish;
    end process;
end architecture;
