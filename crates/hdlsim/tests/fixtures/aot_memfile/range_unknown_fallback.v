`timescale 1ns/1ps
module aot_memfile_range_unknown_fallback;
    reg [7:0] mem [0:1];
    integer finish;
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        $writememh("unknown_range.txt", mem, 0, finish);
        $display("PASS memfile range unknown fallback");
        $finish;
    end
endmodule
