`timescale 1ns/1ps
module wide_sel_write_far_oob;
    reg [199:0] wide;
    reg [3:0] y;
    initial begin
        wide[3:0] = 4'h5;
        wide[300:290] = 11'h7ff;
        y = wide[3:0] & 4'hf;
        if (y !== 4'h5) $display("FAIL wide sel write far oob y=%h", y);
        else $display("PASS wide sel write far oob");
        $finish;
    end
endmodule
