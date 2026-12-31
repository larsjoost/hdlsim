library ieee;
use ieee.std_logic_1164.all;
use std.env.all;
entity aot_tostring_vector_fallback is end entity;
architecture tb of aot_tostring_vector_fallback is
    signal v : std_ulogic_vector(2 downto 0) := "101";
begin
    process
    begin
        wait for 1 ns;
        assert std_ulogic_vector'image(v) = std_ulogic_vector'image(v)
            report "FAIL vector image" severity failure;
        assert std_ulogic_vector'image(v) = "5"
            report "FAIL vector literal image" severity failure;
        assert std_ulogic_vector'image(v) /= "6"
            report "FAIL vector inequality image" severity failure;
        report "vector=" & std_ulogic_vector'image(v);
        report "PASS tostring vector fallback";
        finish;
    end process;
end architecture;
