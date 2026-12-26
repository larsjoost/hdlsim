use std.env.all;
entity aot_fallback_loc is end entity;
architecture tb of aot_fallback_loc is
    signal y : real := 0.0;

    -- Reading the enclosing signal needs an interpreter uplevel shadow
    -- (outside the AOT function subset), so the call below stays an
    -- interpreter-fallback canary.
    function scaled(v : real) return real is
    begin
        return y + v;
    end function;
begin
    y <= scaled(1.5);

    process
    begin
        wait for 1 ns;
        assert y = 1.5 report "FAIL scaled assign" severity failure;
        report "PASS assign location fallback";
        finish;
    end process;
end architecture;
