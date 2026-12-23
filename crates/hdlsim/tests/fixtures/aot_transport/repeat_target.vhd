use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_repeat_target is end entity;
architecture tb of aot_delayed_repeat_target is
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process
    begin
        s(0) <= '1' after 5 ns;
        s(0) <= '0' after 10 ns;
        wait for 6 ns;
        assert s = "0001" report "FAIL earlier target event" severity failure;
        wait for 5 ns;
        assert s = "0000" report "FAIL later target event" severity failure;
        report "PASS delayed repeat target";
        finish;
    end process;
end architecture;
