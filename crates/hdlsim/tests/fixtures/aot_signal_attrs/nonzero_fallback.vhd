library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity attr_nonzero_child is
    port (data : unsigned);
end entity;

architecture tb of attr_nonzero_child is
begin
    process(data)
    begin
        assert data'high >= data'low
            report "FAIL runtime nonzero bounds" severity failure;
    end process;
end architecture;

entity aot_attr_nonzero_fallback is
end entity;

architecture tb of aot_attr_nonzero_fallback is
    signal data : unsigned(3 to 10) := (others => '0');
begin
    uut : entity work.attr_nonzero_child port map (data => data);
    process
    begin
        wait for 1 ns;
        report "PASS runtime attr nonzero fallback";
        finish;
    end process;
end architecture;
