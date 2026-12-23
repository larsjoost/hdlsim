library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_tostring_char is end entity;
architecture tb of aot_tostring_char is
    signal b : std_ulogic := '0';
    signal continuous_img : string(1 to 3);
begin
    continuous_img <= std_ulogic'image(b);
    process
        variable procedural_img : string(1 to 3);
    begin
        wait for 1 ns;
        assert continuous_img = "'0'" report "FAIL initial continuous image" severity failure;
        procedural_img := std_ulogic'image(b);
        assert procedural_img = "'0'" report "FAIL initial procedural image" severity failure;
        b <= '1';
        wait for 1 ns;
        assert continuous_img = "'1'" report "FAIL rising continuous image" severity failure;
        procedural_img := std_ulogic'image(b);
        assert procedural_img = "'1'" report "FAIL rising procedural image" severity failure;
        report "char=" & std_ulogic'image(b);
        b <= '0';
        wait for 1 ns;
        assert continuous_img = "'0'" report "FAIL falling continuous image" severity failure;
        procedural_img := std_ulogic'image(b);
        assert procedural_img = "'0'" report "FAIL falling procedural image" severity failure;
        report "PASS tostring char";
        finish;
    end process;
end architecture;
