library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity report_radix_unknown_rotate is end entity;

architecture tb of report_radix_unknown_rotate is
begin
    process
        variable v : unsigned(7 downto 0) := "1010X101";
    begin
        wait for 1 ns;
        report "rol=" & to_hstring(rotate_left(v, 2));
        report "PASS radix unknown rotate";
        finish;
    end process;
end architecture;
