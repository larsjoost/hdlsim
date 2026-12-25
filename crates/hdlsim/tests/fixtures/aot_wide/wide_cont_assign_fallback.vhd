library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_wide_cont_assign_fallback is
end entity;

architecture tb of aot_wide_cont_assign_fallback is
    signal w : unsigned(255 downto 0) := (others => '0');
    signal src : unsigned(255 downto 0) := (others => '0');
begin
    -- Whole-signal continuous assign on a wide signal: unsupported in AOT
    w <= src;

    process
    begin
        wait for 1 ns;
        src <= (others => '1');
        wait for 1 ns;
        assert w(0) = '1' report "FAIL wide whole assign bit 0" severity failure;
        assert w(255) = '1' report "FAIL wide whole assign bit 255" severity failure;
        report "PASS wide cont assign fallback";
        finish;
    end process;
end architecture;
