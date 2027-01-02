library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity report_nested_arithmetic_image is end entity;

architecture tb of report_nested_arithmetic_image is
begin
    process
        variable x : signed(7 downto 0) := "11111000";
    begin
        wait for 1 ns;
        report "rem=" & integer'image(to_integer(x rem 3));
        report "mod=" & integer'image(to_integer(x mod 3));
        report "div=" & integer'image(to_integer(x / 3));
        report "PASS nested arithmetic image";
        finish;
    end process;
end architecture;
