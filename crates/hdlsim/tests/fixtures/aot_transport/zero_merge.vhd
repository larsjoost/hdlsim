use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_zero_merge is end entity;
architecture tb of aot_delayed_zero_merge is
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process
    begin
        s(0) <= '1' after 0 ns;
        s(1) <= '1' after 0 ns;
        wait for 1 ns;
        assert s = "0011" report "FAIL zero bit merge" severity failure;
        s <= "0000" after 0 ns;
        s(0) <= '1' after 0 ns;
        wait for 1 ns;
        assert s = "0001" report "FAIL zero whole then bit" severity failure;
        s(0) <= '1' after 0 ns;
        s <= "0000" after 0 ns;
        wait for 1 ns;
        assert s = "0000" report "FAIL zero bit then whole" severity failure;
        report "PASS delayed zero merge";
        finish;
    end process;
end architecture;
