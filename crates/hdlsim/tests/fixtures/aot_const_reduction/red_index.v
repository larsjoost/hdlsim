`timescale 1ns/1ps
module red_index;
    reg [63:0] vec;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        b = vec[(&4'b1111) + 4'd3];
        if (b !== 1'b0) $display("FAIL red index b=%b", b);
        else $display("PASS red index");
        $finish;
    end
endmodule
