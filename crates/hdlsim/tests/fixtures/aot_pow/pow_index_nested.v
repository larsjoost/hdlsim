`timescale 1ns/1ps
module pow_index_nested;
    reg [15:0] bits;
    reg y;
    initial begin
        bits = 16'h0080;
        y = bits[4'd15 + (4'd2 ** 4'd3)];
        if (y !== 1'b1) $display("FAIL pow index nested y=%b", y);
        else $display("PASS pow index nested");
        $finish;
    end
endmodule
