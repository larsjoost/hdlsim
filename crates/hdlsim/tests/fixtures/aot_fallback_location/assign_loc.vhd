use std.env.all;
entity aot_fallback_loc is end entity;
architecture tb of aot_fallback_loc is
    signal y : real := 0.0;
    signal t : real := 1.5;

    function scaled(v : real) return real is
    begin
        return y + v;
    end function;
begin
    y <= scaled(t);

    process
    begin
        wait for 1 ns;
        assert y = 1.5 report "FAIL initial uplevel read" severity failure;
        t <= 2.5;
        wait for 1 ns;
        assert y = 4.0 report "FAIL uplevel input update" severity failure;
        report "PASS assign location fallback";
        finish;
    end process;
end architecture;
