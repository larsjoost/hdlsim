`timescale 1ns/1ps
module pow_constant;
    reg [7:0] y;
    reg [3:0] y2;
    reg [1:0] y3;
    reg [7:0] y4;
    initial begin
        y = { (2 ** 3) { 1'b1 } };
        y2 = { (2 ** (1 + 2)) { 1'b1 } };
        y3 = { ($signed(4'hf) ** 4'd2) { 2'b01 } };
        y4 = { (4'd2 ** 6'd3) { 1'b1 } };
        if (y !== 8'hff) $display("FAIL pow constant y=%h", y);
        else if (y2 !== 4'hf) $display("FAIL pow constant y2=%h", y2);
        else if (y3 !== 2'b01) $display("FAIL pow constant y3=%b", y3);
        else if (y4 !== 8'hff) $display("FAIL pow constant y4=%h", y4);
        else $display("PASS pow constant");
        $finish;
    end
endmodule
