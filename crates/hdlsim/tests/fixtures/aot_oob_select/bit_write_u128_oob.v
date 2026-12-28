`timescale 1ns/1ps
module bit_write_u128_oob;
    reg [99:0] vec;
    initial begin
        vec = 100'h8_0000_0000_0000_0000_0000_0000;
        vec[7'd100] = 1'b1;
        if (vec !== 100'h8_0000_0000_0000_0000_0000_0000) $display("FAIL bit write u128 oob vec=%h", vec);
        else $display("PASS bit write u128 oob");
        $finish;
    end
endmodule
