use std.env.all;
entity aot_fallback_loc is end entity;
architecture tb of aot_fallback_loc is
    signal y : real := 0.0;

    -- A loop in the body is outside the AOT function subset (the
    -- definitely-written body proof rejects it), so the call below stays an
    -- interpreter-fallback canary.
    function looped(v : real) return real is
        variable acc : real := 0.0;
    begin
        for i in 1 to 3 loop
            acc := acc + v;
        end loop;
        return acc;
    end function;
begin
    y <= looped(1.5);

    process
    begin
        wait for 1 ns;
        assert y = 4.5 report "FAIL looped assign" severity failure;
        report "PASS assign location fallback";
        finish;
    end process;
end architecture;
