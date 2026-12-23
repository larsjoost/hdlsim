`timescale 1ns/1ps
module aot_memfile_range_cross_fallback;
    reg [7:0] mem [0:1];
    integer finish;
    initial finish = 1;
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        $writememh("cross_range.txt", mem, 0, finish);
        $display("PASS memfile range cross fallback");
        $finish;
    end
endmodule
