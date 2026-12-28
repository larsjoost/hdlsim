`timescale 1ns/1ps
module signed_wide_add_count;
    reg [7:0] y;
    initial begin
        y = { ($signed(65'd1) + $signed(65'd1)) { 1'b1 } };
        if (y !== 8'h03) $display("FAIL signed wide add count %h", y);
        else $display("PASS signed wide add count");
        $finish;
    end
endmodule
