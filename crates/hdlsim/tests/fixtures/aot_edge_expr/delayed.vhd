library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_edge_delayed is end entity;
architecture tb of aot_edge_delayed is
    signal s : std_logic := '0';
    signal seen : integer := 0;
begin
    process(s)
    begin
        if rising_edge(s) and seen < 2 then
            seen <= seen + 1;
        end if;
    end process;
    process
    begin
        s <= transport '1' after 5 ns;
        wait for 6 ns;
        assert seen = 1 report "FAIL delayed rise" severity failure;
        report "PASS edge delayed";
        finish;
    end process;
end architecture;
