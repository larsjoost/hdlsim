library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_transport_stateless is end entity;
architecture tb of aot_transport_stateless is
    signal a : std_logic := '0';
    signal b : std_logic := '0';
begin
    process(a)
    begin
        b <= transport a after 5 ns;
    end process;
    process
    begin
        wait for 1 ns;
        a <= '1';
        wait for 7 ns;
        assert b = '1' report "FAIL stateless transport" severity failure;
        report "PASS transport stateless";
        finish;
    end process;
end architecture;
