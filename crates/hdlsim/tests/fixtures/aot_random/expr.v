`timescale 1ns/1ps
module aot_random_expr;
    reg [31:0] r;
    reg [7:0] y;
    initial begin
        r = $random;
        y = r[7:0] + 8'h01;
        $display("r=%h y=%h", r, y);
        $display("PASS random expr");
        $finish;
    end
endmodule
