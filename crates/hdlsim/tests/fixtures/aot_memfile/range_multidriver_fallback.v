`timescale 1ns/1ps
module aot_memfile_range_multidriver_fallback;
    reg [7:0] mem [0:1];
    integer finish;
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        finish = 1;
        $writememh("multidriver_range.txt", mem, 0, finish);
        $display("PASS memfile range multidriver fallback");
        $finish;
    end
    initial finish = 0;
endmodule
