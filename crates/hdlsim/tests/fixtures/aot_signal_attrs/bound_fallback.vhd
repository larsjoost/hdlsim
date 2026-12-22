library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity attr_bound_child is
    port (data : unsigned);
end entity;

architecture tb of attr_bound_child is
begin
    process(data)
    begin
        assert data'high = 7 report "FAIL runtime port high" severity failure;
    end process;
end architecture;

entity aot_attr_bound_fallback is
end entity;

architecture tb of aot_attr_bound_fallback is
    signal data : unsigned(7 downto 0) := x"A5";
begin
    uut : entity work.attr_bound_child port map (data => data);
    process
    begin
        wait for 1 ns;
        report "PASS runtime attr bound fallback";
        finish;
    end process;
end architecture;
