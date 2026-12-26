`timescale 1ns/1ps
module aot_memfile_read_unknown_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("unknown_read.txt", mem);
        if (mem[1] !== 8'h34) $fatal(1);
        $display("PASS memfile read unknown fallback");
        $finish;
    end
endmodule
