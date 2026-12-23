use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_wide_fallback is end entity;
architecture tb of aot_delayed_wide_fallback is
    signal s : unsigned(128 downto 0) := (others => '0');
begin
    process
    begin
        s(0) <= transport '1' after 5 ns;
        wait for 6 ns;
        assert s(0) = '1' report "FAIL wide delayed" severity failure;
        report "PASS delayed wide fallback";
        finish;
    end process;
end architecture;
