use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_delayed_wide_slice is end entity;
architecture tb of aot_delayed_wide_slice is
    signal s : unsigned(128 downto 0) := (others => '0');
begin
    process
    begin
        s(128 downto 63) <= transport "100000000000000000000000000000000000000000000000000000000000000001" after 5 ns;
        wait for 6 ns;
        assert s(128) = '1' report "FAIL wide delayed msb" severity failure;
        assert s(63) = '1' report "FAIL wide delayed lsb" severity failure;
        assert s(127) = '0' report "FAIL wide delayed middle" severity failure;
        assert s(0) = '0' report "FAIL wide delayed outside" severity failure;
        report "PASS delayed wide slice";
        finish;
    end process;
end architecture;
