`timescale 1ns/1ps
module shl_dynamic_amount_fallback;
    reg [7:0] y;
    reg signed [3:0] amount;
    initial begin
        amount = $urandom_range(15);
        y = $signed(8'h01) << $signed(amount);
        $display("PASS shl dynamic amount fallback y=%h", y);
        $finish;
    end
endmodule
