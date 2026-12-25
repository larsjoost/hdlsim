library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_wide_cont_assign is
end entity;

architecture tb of aot_wide_cont_assign is
    -- 256-bit wide signal driven by continuous assigns
    signal w : unsigned(255 downto 0) := (others => '0');
    signal a : unsigned(7 downto 0) := x"00";
    signal b : unsigned(7 downto 0) := x"00";
    signal bit_src : std_logic := '0';
begin
    -- Continuous assign to constant part-selects of a wide signal
    w(7 downto 0) <= a;
    w(255 downto 248) <= b;
    -- Continuous assign to a constant bit-select of a wide signal
    w(100) <= bit_src;

    process
    begin
        wait for 1 ns;
        assert w(7 downto 0) = x"00" report "FAIL initial low byte" severity failure;
        assert w(255 downto 248) = x"00" report "FAIL initial high byte" severity failure;
        assert w(100) = '0' report "FAIL initial bit 100" severity failure;

        a <= x"AA";
        b <= x"55";
        bit_src <= '1';
        wait for 1 ns;
        assert w(7 downto 0) = x"AA" report "FAIL low byte after assign" severity failure;
        assert w(255 downto 248) = x"55" report "FAIL high byte after assign" severity failure;
        assert w(100) = '1' report "FAIL bit 100 after assign" severity failure;

        -- Change sources again to verify change detection re-triggers
        a <= x"12";
        b <= x"34";
        bit_src <= '0';
        wait for 1 ns;
        assert w(7 downto 0) = x"12" report "FAIL low byte second update" severity failure;
        assert w(255 downto 248) = x"34" report "FAIL high byte second update" severity failure;
        assert w(100) = '0' report "FAIL bit 100 second update" severity failure;

        -- Bits outside the assigned selects stay zero
        assert w(8) = '0' report "FAIL bit 8 untouched" severity failure;
        assert w(99) = '0' report "FAIL bit 99 untouched" severity failure;
        assert w(101) = '0' report "FAIL bit 101 untouched" severity failure;
        assert w(247) = '0' report "FAIL bit 247 untouched" severity failure;

        report "PASS wide cont assign";
        finish;
    end process;
end architecture;
