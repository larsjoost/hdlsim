library ieee;
use ieee.std_logic_1164.all;
use std.env.all;

entity report_radix_unknown is end entity;

architecture tb of report_radix_unknown is
begin
    process
        variable v : std_logic_vector(7 downto 0) := "1010X101";
        variable z : std_logic_vector(7 downto 0) := "10ZZ0101";
    begin
        wait for 1 ns;
        report "hx=" & to_hstring(v);
        report "ox=" & to_ostring(v);
        report "bx=" & to_bstring(v);
        report "hz=" & to_hstring(z);
        report "oz=" & to_ostring(z);
        report "bz=" & to_bstring(z);
        report "PASS radix unknown";
        finish;
    end process;
end architecture;
