library ieee;
use ieee.std_logic_1164.all;
use std.env.all;

entity report_unknown_image is end entity;

architecture tb of report_unknown_image is
begin
    process
        variable v : std_logic_vector(7 downto 0) := "1010X101";
    begin
        wait for 1 ns;
        report "value=" & std_logic_vector'image(v);
        report "PASS unknown image";
        finish;
    end process;
end architecture;
