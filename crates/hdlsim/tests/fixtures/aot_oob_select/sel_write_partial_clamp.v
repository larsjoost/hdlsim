`timescale 1ns/1ps
module sel_write_partial_clamp;
    reg [3:0] vec;
    initial begin
        vec = 4'b1111;
        vec[5:2] = 4'b0100;
        if (vec !== 4'h3) $display("FAIL sel write partial clamp vec=%h", vec);
        else $display("PASS sel write partial clamp");
        $finish;
    end
endmodule
