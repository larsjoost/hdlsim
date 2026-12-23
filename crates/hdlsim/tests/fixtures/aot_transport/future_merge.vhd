use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_future_merge is end entity;
architecture tb of aot_delayed_future_merge is
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process
    begin
        s(0) <= transport '1' after 5 ns;
        s(1) <= transport '1' after 5 ns;
        wait for 6 ns;
        assert s = "0011" report "FAIL future bit merge" severity failure;
        s <= transport "0000" after 5 ns;
        s(0) <= transport '1' after 5 ns;
        wait for 6 ns;
        assert s = "0001" report "FAIL future whole then bit" severity failure;
        s(0) <= transport '1' after 5 ns;
        s <= transport "0000" after 5 ns;
        wait for 6 ns;
        assert s = "0000" report "FAIL future bit then whole" severity failure;
        report "PASS delayed future merge";
        finish;
    end process;
end architecture;
