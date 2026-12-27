`timescale 1ns/1ps
module pow_constant_divrem_signed;
    reg [15:0] table;
    reg [15:0] y0;
    reg [15:0] y1;
    reg [7:0] y2;
    reg y3;
    reg y4;
    reg y5;
    initial begin
        table = 16'ha55a;
        y0 = { (4'd2 ** ($signed(4'd6) / 4'd3)) { 1'b1 } };
        y1 = { (4'd3 ** ($signed(4'h9) % 4'd3)) { 1'b1 } };
        y2 = { (2 ** (6 / 3)) { 1'b1 } };
        y3 = table[($signed(4'ha) / 8'd3) ** 8'd2];
        y4 = table[($signed(4'd6) / 4'hf) ** 4'd3];
        y5 = table[($signed(4'ha) / $signed(4'hd)) ** 4'd2];
        if (y0 !== 16'h000f) $display("FAIL signed div count y0=%h", y0);
        else if (y1 !== 16'h01ff) $display("FAIL signed mod count y1=%h", y1);
        else if (y2 !== 8'h0f) $display("FAIL unsized signed div count y2=%h", y2);
        else if (y3 !== table[4]) $display("FAIL signed mixed-width div index y3=%b", y3);
        else if (y4 !== table[8]) $display("FAIL signed equal-width div index y4=%b", y4);
        else if (y5 !== table[4]) $display("FAIL signed both div index y5=%b", y5);
        else $display("PASS pow constant divrem signed");
        $finish;
    end
endmodule
