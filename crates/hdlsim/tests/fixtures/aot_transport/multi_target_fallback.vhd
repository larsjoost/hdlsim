use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_multi_target_fallback is end entity;
architecture tb of aot_delayed_multi_target_fallback is
    signal s : std_logic_vector(1 downto 0) := "00";
begin
    process
    begin
        s(0) <= transport '1' after 5 ns;
        wait;
    end process;
    process
    begin
        s(1) <= transport '1' after 5 ns;
        wait;
    end process;
    process
    begin
        wait for 6 ns;
        assert s = "11" report "FAIL multi target" severity failure;
        report "PASS delayed multi target fallback";
        finish;
    end process;
end architecture;
