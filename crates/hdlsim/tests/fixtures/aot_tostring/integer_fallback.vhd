use std.env.all;
entity aot_tostring_integer_fallback is end entity;
architecture tb of aot_tostring_integer_fallback is
    signal i : integer := 7;
begin
    process
    begin
        wait for 1 ns;
        assert integer'image(i) = "7" report "FAIL integer image" severity failure;
        report "int=" & integer'image(i);
        i <= -7;
        wait for 1 ns;
        assert integer'image(i) = "-7" report "FAIL negative integer image" severity failure;
        report "int_negative=" & integer'image(i);
        report "PASS tostring integer fallback";
        finish;
    end process;
end architecture;
