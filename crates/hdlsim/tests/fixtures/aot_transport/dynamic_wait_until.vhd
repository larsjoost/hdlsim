library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_dynamic_wait_until is end entity;
architecture tb of aot_delayed_dynamic_wait_until is
    signal s : std_logic := '0';
begin
    process
        variable d : time := 5 ns;
    begin
        s <= transport '1' after d;
        d := 10 ns;
        wait until s = '1';
        report "PASS delayed dynamic wait until";
        finish;
    end process;
end architecture;
