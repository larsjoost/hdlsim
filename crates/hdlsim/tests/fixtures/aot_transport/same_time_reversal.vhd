use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_same_time_reversal is end entity;
architecture tb of aot_delayed_same_time_reversal is
    signal s : std_logic_vector(3 downto 0) := "0000";
    signal seen : integer := 0;
begin
    process(s)
    begin
        seen <= seen + 1;
    end process;
    process
    begin
        s(0) <= transport '1' after 5 ns;
        s(0) <= transport '0' after 5 ns;
        wait for 6 ns;
        assert s = "0000" report "FAIL reversal value" severity failure;
        assert seen = 1 report "FAIL reversal wakeup" severity failure;
        report "PASS delayed same time reversal";
        finish;
    end process;
end architecture;
