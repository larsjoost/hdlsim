library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity report_radix_to_string_fallback is end entity;

architecture tb of report_radix_to_string_fallback is
begin
    process
        variable v : unsigned(7 downto 0) := x"B2";
    begin
        wait for 1 ns;
        report "bits=" & to_string(v);
        report "PASS radix to_string fallback";
        finish;
    end process;
end architecture;
