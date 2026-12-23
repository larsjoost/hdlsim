`timescale 1ns/1ps
module aot_real_arith_v;
    real a = 1.5;
    real b = 2.0;
    real c = 0.0;
    real x;
    initial begin
        // Addition
        x = a + b;
        if (x != 3.5) $display("FAIL add");

        // Subtraction
        x = a - b;
        if (x != -0.5) $display("FAIL sub");

        // Multiplication
        x = a * b;
        if (x != 3.0) $display("FAIL mul");

        // Division
        x = b / a;
        if (x < 1.33 || x > 1.34) $display("FAIL div");

        // Negation
        x = -a;
        if (x != -1.5) $display("FAIL neg");

        // Comparison: less than
        if (!(a < b)) $display("FAIL lt");
        if (b < a) $display("FAIL lt2");

        // Comparison: greater than
        if (!(b > a)) $display("FAIL gt");

        // Comparison: equal
        if (!(a == a)) $display("FAIL eq");
        if (a == b) $display("FAIL eq2");

        // Comparison: not equal
        if (!(a != b)) $display("FAIL ne");

        // Comparison: less or equal
        if (!(a <= a)) $display("FAIL le");
        if (!(a <= b)) $display("FAIL le2");

        // Comparison: greater or equal
        if (!(b >= a)) $display("FAIL ge");
        if (!(a >= a)) $display("FAIL ge2");

        // Power
        x = a ** 2.0;
        if (x != 2.25) $display("FAIL pow");

        // Signal assignment with real arithmetic
        c = a + b;
        #1;
        if (c != 3.5) $display("FAIL signal assign");

        $display("PASS real arith v");
        $finish;
    end
endmodule
