`timescale 1ns/1ps
module aot_memfile_loop_fallback;
    reg [7:0] mem [0:1];
    integer i;
    initial begin
        for (i = 0; i < 2; i = i + 1) mem[i] = 8'h12;
        $writememh("loop.txt", mem);
        $display("PASS memfile loop fallback");
        $finish;
    end
endmodule
