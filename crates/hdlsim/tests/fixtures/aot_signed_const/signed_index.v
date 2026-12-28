`timescale 1ns/1ps
module signed_index;
    reg [63:0] vec;
    reg [3:0] y;
    reg b;
    initial begin
        vec = 64'h0123_4567_89ab_cdef;
        b = vec[($signed(4'hf) - 6'd1)];
        y = vec[($signed(4'hf) - 6'd1) -: 4];
        if (b !== 1'b0 || y !== 4'h0) $display("FAIL signed index read b=%b y=%h", b, y);
        vec = 64'h0;
        vec[($signed(4'hf) - 6'd1)] = 1'b1;
        vec[($signed(4'hf) - 6'd3) -: 4] = 4'hf;
        if (vec !== 64'h5e00_0000_0000_0000) $display("FAIL signed index write %h", vec);
        else $display("PASS signed index");
        $finish;
    end
endmodule
