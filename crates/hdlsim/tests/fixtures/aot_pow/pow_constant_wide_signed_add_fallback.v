`timescale 1ns/1ps
module pow_constant_wide_signed_add_fallback;
    reg [7:0] y;
    initial begin
        y = { (4'd2 ** ($signed(65'd1) + $signed(65'd1))) { 1'b1 } };
        if (y !== 8'h0f) $display("FAIL pow constant wide signed add y=%h", y);
        else $display("PASS pow constant wide signed add fallback");
        $finish;
    end
endmodule
