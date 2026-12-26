`timescale 1ns/1ps
module aot_memfile_read_short_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("short.txt", mem);
        if (mem[0] !== 8'h12) $fatal(1);
        $display("PASS memfile read short fallback");
        $finish;
    end
endmodule
