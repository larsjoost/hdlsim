`timescale 1ns/1ps
module not_add_idx;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0000_0000_0000_0002;
        b = vec[!(4'd15 + 4'd1)];
        if (b !== 1'b1) $display("FAIL not add idx b=%b", b);
        else $display("PASS not add idx");
        $finish;
    end
endmodule
