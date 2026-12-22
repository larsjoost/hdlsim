library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity attr_length_child is
    port (data : unsigned);
end entity;

architecture tb of attr_length_child is
begin
    process(data)
    begin
        assert data'length = 8 report "FAIL runtime port length" severity failure;
    end process;
end architecture;

entity aot_attr_length is
end entity;

architecture tb of aot_attr_length is
    signal descending_data : unsigned(7 downto 0) := x"A5";
    signal ascending_data : unsigned(0 to 7) := x"5A";
begin
    descending_uut : entity work.attr_length_child
        port map (data => descending_data);
    ascending_uut : entity work.attr_length_child
        port map (data => ascending_data);
    process
    begin
        wait for 1 ns;
        report "PASS runtime attr length";
        finish;
    end process;
end architecture;
