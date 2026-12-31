library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_tostring_vector_unknown is end entity;
architecture tb of aot_tostring_vector_unknown is
    signal v : std_ulogic_vector(2 downto 0) := "101";
begin
    process
    begin
        wait for 1 ns;
        v <= "1X1";
        wait for 1 ns;
        assert std_ulogic_vector'image(v) = string'("x")
            report "FAIL vector unknown image" severity failure;
        report "vector_x=" & std_ulogic_vector'image(v);
        v <= "ZZZ";
        wait for 1 ns;
        assert std_ulogic_vector'image(v) = string'("x")
            report "FAIL vector high-impedance image" severity failure;
        report "vector_z=" & std_ulogic_vector'image(v);
        report "PASS tostring vector unknown";
        finish;
    end process;
end architecture;
