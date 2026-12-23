library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_transport_basic is end entity;
architecture tb of aot_transport_basic is
    signal s : std_logic := '0';
begin
    process
        variable v : std_logic := '1';
    begin
        s <= transport v after 5 ns;
        v := '0';
        s <= transport '0' after 10 ns;
        wait for 7 ns;
        assert s = '1' report "FAIL dynamic rhs" severity failure;
        wait for 5 ns;
        assert s = '0' report "FAIL second transaction" severity failure;
        s <= transport '1' after 5 ns;
        s <= transport '0' after 3 ns;
        wait for 4 ns;
        assert s = '0' report "FAIL cancellation early" severity failure;
        wait for 4 ns;
        assert s = '0' report "FAIL cancellation late" severity failure;
        s <= transport '1' after 0 ns;
        wait for 0 ns;
        assert s = '1' report "FAIL transport zero" severity failure;
        s <= '0' after 0 ns;
        wait for 0 ns;
        assert s = '0' report "FAIL inertial zero" severity failure;
        report "PASS transport basic";
        finish;
    end process;
end architecture;
