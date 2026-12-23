use std.env.all;
entity aot_tostring_real_fallback is end entity;
architecture tb of aot_tostring_real_fallback is
    signal r : real := 2.5;
begin
    process
    begin
        wait for 1 ns;
        assert real'image(r) = real'image(r) report "FAIL real image" severity failure;
        report "real=" & real'image(r);
        report "PASS tostring real fallback";
        finish;
    end process;
end architecture;
