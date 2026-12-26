library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity attr_bounds_child is
    port (data : unsigned);
end entity;

architecture tb of attr_bounds_child is
begin
    process(data)
    begin
        assert data'high = 7 report "FAIL runtime port high" severity failure;
        assert data'low = 0 report "FAIL runtime port low" severity failure;
    end process;
end architecture;

entity aot_attr_bounds is
end entity;

architecture tb of aot_attr_bounds is
    signal descending_data : unsigned(7 downto 0) := x"A5";
    signal ascending_data : unsigned(0 to 7) := x"5A";
begin
    descending_uut : entity work.attr_bounds_child
        port map (data => descending_data);
    ascending_uut : entity work.attr_bounds_child
        port map (data => ascending_data);
    process
    begin
        wait for 1 ns;
        report "PASS runtime attr bounds";
        finish;
    end process;
end architecture;
