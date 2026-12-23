library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_dynamic_inertial is end entity;
architecture tb of aot_delayed_dynamic_inertial is
    signal s : std_logic := '0';
begin
    process
        variable d : time := 5 ns;
    begin
        s <= '1' after 3 ns;
        s <= '0' after d;
        wait for 4 ns;
        assert s = '0' report "FAIL dynamic inertial rejection" severity failure;
        wait for 2 ns;
        assert s = '0' report "FAIL dynamic inertial new transaction" severity failure;
        report "PASS delayed dynamic inertial";
        finish;
    end process;
end architecture;
