`timescale 1ns/1ps
module sel_write_reversed;
    reg [3:0] vec;
    initial begin
        vec = 4'b0000;
        vec[0:3] = 4'hf;
        if (vec !== 4'h1) $display("FAIL sel write reversed vec=%h", vec);
        else $display("PASS sel write reversed");
        $finish;
    end
endmodule
