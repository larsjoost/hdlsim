`timescale 1ns/1ps
module pow_constant_divrem_signed_fallback;
    reg [7:0] y0;
    reg [7:0] y1;
    reg [3:0] d;
    initial begin
        d = 4'd3;
        y0 = { (4'd2 ** ($signed(4'd6) / d)) { 1'b1 } };
        d = 4'd2;
        y1 = { (4'd2 ** ($signed(4'd6) / d)) { 1'b1 } };
        if (y0 !== 8'h0f) $display("FAIL pow constant signed div y0=%h", y0);
        else if (y1 !== 8'hff) $display("FAIL pow constant latest div y1=%h", y1);
        else $display("PASS pow constant divrem signed fallback");
        $finish;
    end
endmodule
