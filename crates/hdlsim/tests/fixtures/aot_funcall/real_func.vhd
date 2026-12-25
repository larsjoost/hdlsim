use std.env.all;

entity aot_real_func is end entity;

architecture tb of aot_real_func is
    signal in_v : real := 8.0;
    signal out_v : real := 0.0;
    signal count : integer := 3;

    -- Real formal + integer formal, real return, real local, if/else.
    function scale(x : real; k : integer) return real is
        variable acc : real;
    begin
        acc := x * 2.0;
        if k > 0 then
            acc := acc * real(k);
        else
            acc := acc / 2.0;
        end if;
        return acc + 0.5;
    end function;

    -- Negative real result through a real local.
    function centered(x : real; mid : real) return real is
        variable d : real;
    begin
        d := x - mid;
        d := d * 0.5;
        return -d;
    end function;

    -- Integer return decided by a real comparison.
    function quantized(x : real) return integer is
        variable big : boolean;
    begin
        big := x >= 4.0;
        if big then
            return 1;
        end if;
        return 0;
    end function;
begin
    out_v <= scale(in_v, count);

    process
        variable r : real;
        variable n : integer;
    begin
        wait for 1 ns;
        -- 8.0 * 2.0 * 3 + 0.5 = 48.5
        assert out_v = 48.5
            report "FAIL concurrent scale" severity failure;

        -- A real call nested inside real arithmetic:
        -- -(10.0 - 4.0) * 0.5 * 2.0 + 1.0 = -5.0
        r := centered(10.0, 4.0) * 2.0 + 1.0;
        assert r = -5.0
            report "FAIL centered in arith" severity failure;

        n := quantized(in_v);
        assert n = 1
            report "FAIL quantized high" severity failure;
        n := quantized(1.0);
        assert n = 0
            report "FAIL quantized low" severity failure;

        -- The else arm: 1.0 * 2.0 / 2.0 + 0.5 = 1.5
        r := scale(1.0, 0);
        assert r = 1.5
            report "FAIL scale zero branch" severity failure;

        report "PASS real func";
        std.env.finish;
    end process;
end architecture;
