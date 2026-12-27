`timescale 1ns/1ps
module pow_constant_signed_extended;
    reg [15:0] table;
    reg [127:0] bits;
    reg y;
    initial begin
        table = 16'ha55a;
        bits = { ($signed(4'hf) ** 6'd3) { 2'b01 } };
        if (bits !== {63 {2'b01}}) $display("FAIL signed pow replication %h", bits);
        y = table[$signed(4'h2) ** 6'd3];
        if (y !== table[8]) $display("FAIL signed pow index %b", y);
        y = table[$signed(4'h8) ** 6'd2];
        if (y !== table[0]) $display("FAIL signed pow wrap %b", y);
        y = table[$signed(4'hf) + 6'd1];
        if (y !== table[0]) $display("FAIL signed add wrap %b", y);
        y = table[$signed(4'h2) + 6'd3];
        if (y !== table[5]) $display("FAIL signed add index %b", y);
        $display("PASS pow constant signed extended");
        $finish;
    end
endmodule
