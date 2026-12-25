library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_wide_cont_assign_concat is
end entity;

architecture tb of aot_wide_cont_assign_concat is
    -- 256-bit wide signal driven by continuous assigns to part-selects
    signal w : unsigned(255 downto 0) := (others => '0');
    signal lo : unsigned(7 downto 0) := x"00";
    signal hi : unsigned(7 downto 0) := x"00";
    -- 256-bit wide signal with cross-chunk part-select assign
    signal x : unsigned(255 downto 0) := (others => '0');
    signal mid : unsigned(15 downto 0) := x"0000";
begin
    -- Continuous assigns to separate part-selects of a wide signal
    w(15 downto 8) <= lo;
    w(255 downto 248) <= hi;

    -- Cross-chunk part-select: bits 135..120 span 64-bit chunks 1 and 2
    x(135 downto 120) <= mid;

    process
    begin
        wait for 1 ns;
        lo <= x"AB";
        hi <= x"CD";
        mid <= x"BEEF";
        wait for 1 ns;

        assert w(15 downto 8) = x"AB" report "FAIL concat lo" severity failure;
        assert w(255 downto 248) = x"CD" report "FAIL concat hi" severity failure;
        assert w(7 downto 0) = x"00" report "FAIL concat gap low" severity failure;
        assert w(23 downto 16) = x"00" report "FAIL concat gap mid" severity failure;
        assert w(247 downto 240) = x"00" report "FAIL concat gap high" severity failure;

        assert x(135 downto 120) = x"BEEF" report "FAIL cross-chunk select" severity failure;
        assert x(119 downto 112) = x"00" report "FAIL cross-chunk low" severity failure;
        assert x(143 downto 136) = x"00" report "FAIL cross-chunk high" severity failure;

        -- Update again to verify fixpoint re-evaluation
        lo <= x"11";
        hi <= x"22";
        mid <= x"CAFE";
        wait for 1 ns;
        assert w(15 downto 8) = x"11" report "FAIL concat lo second" severity failure;
        assert w(255 downto 248) = x"22" report "FAIL concat hi second" severity failure;
        assert x(135 downto 120) = x"CAFE" report "FAIL cross-chunk second" severity failure;

        report "PASS wide cont assign concat";
        finish;
    end process;
end architecture;
