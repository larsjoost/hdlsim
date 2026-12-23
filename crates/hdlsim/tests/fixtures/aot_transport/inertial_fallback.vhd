library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_transport_inertial_fallback is end entity;
architecture tb of aot_transport_inertial_fallback is
    signal s : std_logic := '0';
begin
    process
    begin
        s <= '1' after 5 ns;
        wait for 6 ns;
        assert s = '1' report "FAIL inertial" severity failure;
        report "PASS transport inertial fallback";
        finish;
    end process;
end architecture;
