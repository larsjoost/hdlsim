use std.env.all;
entity aot_uplevel_write_real is end entity;
architecture tb of aot_uplevel_write_real is
    signal gain_s : real := 3.0;
    signal y : real := 0.0;
    function scaled(v : real) return real is
    begin
        gain_s <= 5.0;
        return v * gain_s;
    end function;
begin
    process
    begin
        wait for 1 ns;
        y <= scaled(1.5);
        wait for 1 ns;
        assert y = 7.5 report "FAIL real uplevel return" severity failure;
        assert gain_s = 3.0 report "FAIL real uplevel flat write" severity failure;
        report "PASS uplevel write real";
        finish;
    end process;
end architecture;
