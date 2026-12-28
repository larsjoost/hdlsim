`timescale 1ns/1ps
module sel_read_u128_partial_oob;
    reg [99:0] vec;
    reg [3:0] y;
    initial begin
        vec = 100'h8_0000_0000_0000_0000_0000_0000;
        y = vec[7'd100 +: 4];
        if (y !== 4'h1) $display("FAIL sel read u128 partial oob y=%h", y);
        else $display("PASS sel read u128 partial oob");
        $finish;
    end
endmodule
