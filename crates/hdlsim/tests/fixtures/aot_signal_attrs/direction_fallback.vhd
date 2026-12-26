library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity attr_direction_child is
    port (data : unsigned);
end entity;

architecture tb of attr_direction_child is
begin
    process(data)
    begin
        assert data'left = 7 report "FAIL runtime port left" severity failure;
    end process;
end architecture;

entity aot_attr_direction_fallback is
end entity;

architecture tb of aot_attr_direction_fallback is
    signal data : unsigned(7 downto 0) := x"A5";
begin
    uut : entity work.attr_direction_child port map (data => data);
    process
    begin
        wait for 1 ns;
        report "PASS runtime attr direction fallback";
        finish;
    end process;
end architecture;
