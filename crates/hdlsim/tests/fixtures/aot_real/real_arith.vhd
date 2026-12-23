use std.env.all;
entity aot_real_arith is end entity;
architecture tb of aot_real_arith is
    signal a : real := 1.5;
    signal b : real := 2.0;
    signal c : real := 0.0;
begin
    process
        variable x : real;
        variable y : real;
    begin
        -- Addition
        x := a + b;
        assert x = 3.5 report "FAIL add" severity failure;

        -- Subtraction
        x := a - b;
        assert x = -0.5 report "FAIL sub" severity failure;

        -- Multiplication
        x := a * b;
        assert x = 3.0 report "FAIL mul" severity failure;

        -- Division
        x := b / a;
        assert x = 1.3333333333333333 report "FAIL div" severity failure;

        -- Negation
        x := -a;
        assert x = -1.5 report "FAIL neg" severity failure;

        -- Abs
        x := abs (-a);
        assert x = 1.5 report "FAIL abs" severity failure;

        -- Comparison: less than
        assert (a < b) report "FAIL lt" severity failure;
        assert not (b < a) report "FAIL lt2" severity failure;

        -- Comparison: greater than
        assert (b > a) report "FAIL gt" severity failure;

        -- Comparison: equal
        assert (a = a) report "FAIL eq" severity failure;
        assert not (a = b) report "FAIL eq2" severity failure;

        -- Comparison: not equal
        assert (a /= b) report "FAIL ne" severity failure;

        -- Comparison: less or equal
        assert (a <= a) report "FAIL le" severity failure;
        assert (a <= b) report "FAIL le2" severity failure;

        -- Comparison: greater or equal
        assert (b >= a) report "FAIL ge" severity failure;
        assert (a >= a) report "FAIL ge2" severity failure;

        -- Power
        x := a ** 2.0;
        assert x = 2.25 report "FAIL pow" severity failure;

        -- Signal assignment with real arithmetic
        c <= a + b;
        wait for 1 ns;
        assert c = 3.5 report "FAIL signal assign" severity failure;

        -- Mixed integer/real: integer converted to real
        x := a + 1.0;
        assert x = 2.5 report "FAIL mixed add" severity failure;

        report "PASS real arith";
        finish;
    end process;
end architecture;
