`timescale 1ns/1ps
module pow_constant_signed_addsub;
    reg [15:0] y0;
    reg [15:0] y1;
    reg [15:0] y2;
    initial begin
        y0 = { (4'd2 ** (6'd1 + $signed(4'hf))) { 1'b1 } };
        y1 = { (4'd2 ** (6'd1 - $signed(4'hf))) { 1'b1 } };
        y2 = { ($signed(6'd2) ** ($signed(6'd2) + $signed(4'hf))) { 1'b1 } };
        if (y0 !== 16'h0001) $display("FAIL signed add count y0=%h", y0);
        else if (y1 !== 16'h000f) $display("FAIL signed sub count y1=%h", y1);
        else if (y2 !== 16'h0003) $display("FAIL signed add exponent y2=%h", y2);
        else $display("PASS pow constant signed addsub");
        $finish;
    end
endmodule
