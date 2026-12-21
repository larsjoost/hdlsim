`timescale 1ns/1ps
module pow_signed;
    reg [15:0] a16;
    reg [15:0] b16;
    reg [7:0] a8;
    reg [15:0] y0;
    reg [15:0] y1;
    reg [15:0] y2;
    reg [15:0] y3;
    initial begin
        a16 = 16'hfffe; b16 = 16'd15; y0 = $signed(a16) ** $signed(b16);
        a16 = 16'hfffe; b16 = 16'd14; y1 = $signed(a16) ** $signed(b16);
        a8 = 8'hfe; b16 = 16'd3; y2 = $signed(a8) ** $signed(b16);
        a8 = 8'h02; b16 = 16'd3; y3 = $signed(a8) ** $signed(b16);
        if (y0 !== 16'h8000) $display("FAIL pow signed odd y0=%h", y0);
        else if (y1 !== 16'h4000) $display("FAIL pow signed even y1=%h", y1);
        else if (y2 !== 16'hfff8) $display("FAIL pow signed extended y2=%h", y2);
        else if (y3 !== 16'h0008) $display("FAIL pow signed positive y3=%h", y3);
        else $display("PASS pow signed");
        $finish;
    end
endmodule
