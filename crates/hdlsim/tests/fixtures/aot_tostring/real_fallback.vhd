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
        r <= 0.5;
        wait for 1 ns;
        assert real'image(r) = "5.000000e-01" report "FAIL negative exponent" severity failure;
        report "real_half=" & real'image(r);
        r <= -1.5;
        wait for 1 ns;
        assert real'image(r) = "-1.500000e+00" report "FAIL negative real" severity failure;
        report "real_negative=" & real'image(r);
        r <= 150.0;
        wait for 1 ns;
        assert real'image(r) = "1.500000e+02" report "FAIL positive exponent" severity failure;
        report "real_large=" & real'image(r);
        r <= 0.0;
        wait for 1 ns;
        assert real'image(r) = "0.000000e+00" report "FAIL zero real" severity failure;
        report "real_zero=" & real'image(r);
        report "PASS tostring real fallback";
        finish;
    end process;
end architecture;
