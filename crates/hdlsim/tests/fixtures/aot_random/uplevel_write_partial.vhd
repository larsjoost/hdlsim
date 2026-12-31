use ieee.std_logic_1164.all;
use std.env.all;
entity aot_uplevel_write_partial is end entity;
architecture tb of aot_uplevel_write_partial is
    subtype vec_t is std_logic_vector(3 downto 0);
    signal bits_s : vec_t := "0011";
    signal y : vec_t := "0000";
    function clear_bit(v : vec_t) return vec_t is
    begin
        bits_s(1) <= '0';
        return bits_s;
    end function;
begin
    process
    begin
        wait for 1 ns;
        y <= clear_bit(bits_s);
        wait for 1 ns;
        assert y = "0001" report "FAIL partial uplevel return" severity failure;
        assert bits_s = "0011" report "FAIL partial uplevel flat write" severity failure;
        report "PASS uplevel write partial";
        finish;
    end process;
end architecture;
