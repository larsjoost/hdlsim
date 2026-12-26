use std.env.all;

entity aot_loop_enum_mathreal is end entity;

architecture tb of aot_loop_enum_mathreal is
    type op_mode_t is (direct, inverse, unity, bounded);

    signal width_g : integer := 5;
    signal mode_g : op_mode_t := inverse;
    signal gain_v : real := 0.0;

    -- Enum formal + bounded for-loop over a case on the enum, real
    -- accumulation through sqrt/powf in the loop body.
    function mode_gain(
        constant width : integer;
        constant mode : op_mode_t)
      return real is
        variable acc : real := 2.0;
    begin
        if (mode = unity or mode = inverse) then
            acc := 1.0;
        end if;
        for i in 1 to width - 1 loop
            case mode is
                when direct =>
                    acc := acc * sqrt(1.0 + 2.0 ** (-2.0 * real(i)));
                when inverse | unity =>
                    acc := acc * sqrt(1.0 - 2.0 ** (-2.0 * real(i)));
                when bounded =>
                    acc := 3.0;
            end case;
        end loop;
        if (mode = direct) then
            acc := acc / 2.0;
        end if;
        return acc;
    end function;

    -- One-arg overload delegating to the two-arg form with a bare enum
    -- literal actual (32-bit position constant against the 2-bit formal).
    -- A literal width keeps the body uplevel-free (a global-signal read
    -- here would need an interpreter uplevel shadow — outside the subset).
    function mode_gain(constant mode : op_mode_t) return real is
    begin
        return mode_gain(4, mode);
    end function;

    -- Real math_real op through a call chain.
    function half_root(x : real) return real is
    begin
        return sqrt(x) / 2.0;
    end function;

    -- Assert inside a function body (lowered to a statement syscall):
    -- the guard path fires with severity error — prints and continues in
    -- both backends — and returns exactly 0.0. LRM math_real SQRT shape.
    function guarded_root(x : real) return real is
    begin
        if x < 0.0 then
            assert false report "negative root in guarded_root" severity error;
            return 0.0;
        end if;
        return sqrt(x);
    end function;
begin
    process
        variable r : real;
    begin
        wait for 1 ns;
        -- width 5, inverse: 4 loop factors of sqrt(1 - 2^(-2i)) ≈ 0.8303.
        gain_v <= mode_gain(width_g, inverse);
        wait for 1 ns;
        assert gain_v > 0.83 and gain_v < 0.84
            report "FAIL loop enum gain" severity failure;

        -- Bare enum literal as the only actual: the 1-arg body delegates
        -- with a literal width (width 4, direct: 3 factors ≈ 1.1613).
        gain_v <= mode_gain(direct);
        wait for 1 ns;
        assert gain_v > 1.16 and gain_v < 1.17
            report "FAIL direct gain" severity failure;

        gain_v <= mode_gain(bounded);
        wait for 1 ns;
        assert gain_v = 3.0
            report "FAIL bounded gain" severity failure;

        -- math_real through a nested real call: sqrt(8)/2 = 1.414...
        r := half_root(8.0);
        assert r > 1.414 and r < 1.415
            report "FAIL nested sqrt" severity failure;

        -- Function-body assert, valid path: guard not taken, sqrt(9)=3.
        r := guarded_root(9.0);
        assert r > 2.999 and r < 3.001
            report "FAIL guarded root valid" severity failure;

        -- Function-body assert, guard path: severity error prints and
        -- the run continues; the guard returns exactly 0.0. The wait
        -- lets the interpreter drain its latched fn-report before the
        -- next call (a same-delta finish would drop it).
        r := guarded_root(-4.0);
        assert r = 0.0
            report "FAIL guarded root guard" severity failure;
        wait for 1 ns;

        report "PASS loop enum mathreal";
        std.env.finish;
    end process;
end architecture;
