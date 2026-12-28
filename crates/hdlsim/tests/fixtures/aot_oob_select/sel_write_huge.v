`timescale 1ns/1ps
module sel_write_huge;
    reg [3:0] vec;
    initial begin
        vec = 4'b0000;
        vec[200:0] = 9'h1ff;
        if (vec !== 4'hf) $display("FAIL sel write huge vec=%h", vec);
        else $display("PASS sel write huge");
        $finish;
    end
endmodule
