library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_inertial is end entity;
architecture tb of aot_delayed_inertial is
    signal s : std_logic := '0';
begin
    process
    begin
        s <= '1' after 3 ns;
        s <= '0' after 5 ns;
        wait for 4 ns;
        assert s = '0' report "FAIL inertial rejected earlier pulse" severity failure;
        wait for 2 ns;
        assert s = '0' report "FAIL inertial new transaction" severity failure;
        report "PASS delayed inertial";
        finish;
    end process;
end architecture;
