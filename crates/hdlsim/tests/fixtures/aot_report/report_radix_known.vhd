library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity report_radix_known is end entity;

architecture tb of report_radix_known is
begin
    process
        variable v8 : unsigned(7 downto 0) := x"B2";
        variable v5 : unsigned(4 downto 0) := "10101";
        variable v3 : unsigned(2 downto 0) := "101";
        variable v9 : unsigned(8 downto 0) := "110101011";
        variable v128 : unsigned(127 downto 0) := x"0123456789ABCDEFFEDCBA9876543210";
        variable b1 : std_logic := '1';
    begin
        wait for 1 ns;
        report "h8=" & to_hstring(v8);
        report "o8=" & to_ostring(v8);
        report "b8=" & to_bstring(v8);
        report "h5=" & to_hstring(v5);
        report "o5=" & to_ostring(v5);
        report "b5=" & to_bstring(v5);
        report "h3=" & to_hstring(v3);
        report "o3=" & to_ostring(v3);
        report "h9=" & to_hstring(v9);
        report "o9=" & to_ostring(v9);
        report "h1=" & to_hstring(b1);
        report "rol=" & to_hstring(rotate_left(v8, 2));
        report "ror=" & to_hstring(rotate_right(v8, 2));
        report "h128=" & to_hstring(v128);
        report "o128=" & to_ostring(v128);
        report "b128=" & to_bstring(v128);
        report "PASS radix known";
        finish;
    end process;
end architecture;
