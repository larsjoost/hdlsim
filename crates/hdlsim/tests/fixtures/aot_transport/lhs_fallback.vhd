library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_transport_lhs_fallback is end entity;
architecture tb of aot_transport_lhs_fallback is
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process
    begin
        s(0) <= transport '1' after 5 ns;
        wait for 6 ns;
        assert s(0) = '1' report "FAIL complex lhs" severity failure;
        report "PASS transport lhs fallback";
        finish;
    end process;
end architecture;
