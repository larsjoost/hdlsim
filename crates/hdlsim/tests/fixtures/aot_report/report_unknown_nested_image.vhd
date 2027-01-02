library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity report_unknown_nested_image is end entity;

architecture tb of report_unknown_nested_image is
begin
    process
        variable x : signed(7 downto 0) := "1111X000";
    begin
        wait for 1 ns;
        report "rem=" & integer'image(to_integer(x rem 3));
        report "PASS unknown nested image";
        finish;
    end process;
end architecture;
