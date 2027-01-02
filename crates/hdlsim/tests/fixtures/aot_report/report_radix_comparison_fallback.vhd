library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity report_radix_comparison_fallback is end entity;

architecture tb of report_radix_comparison_fallback is
begin
    process
        variable v : unsigned(7 downto 0) := x"B2";
    begin
        wait for 1 ns;
        assert to_hstring(v) = "B2"
            report "FAIL radix comparison" severity failure;
        report "PASS radix comparison fallback";
        finish;
    end process;
end architecture;
