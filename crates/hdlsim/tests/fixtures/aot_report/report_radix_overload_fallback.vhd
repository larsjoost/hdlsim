library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity report_radix_overload_fallback is end entity;

architecture tb of report_radix_overload_fallback is
    function to_hstring(v : unsigned) return string is
    begin
        return "user";
    end function;
begin
    process
        variable v : unsigned(7 downto 0) := x"B2";
    begin
        wait for 1 ns;
        report "value=" & to_hstring(v);
        report "PASS radix overload fallback";
        finish;
    end process;
end architecture;
