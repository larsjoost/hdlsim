`timescale 1ns/1ps
module wide_sel_write_partial;
    reg [199:0] wide;
    reg [3:0] y;
    initial begin
        wide[199:196] = 4'h0;
        wide[205:198] = 8'hff;
        y = wide[199:196] & 4'hf;
        if (y !== 4'hc) $display("FAIL wide sel write partial y=%h", y);
        else $display("PASS wide sel write partial");
        $finish;
    end
endmodule
