`timescale 1ns/1ps
module aot_memfile_read_repeated_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("read.txt", mem);
        $readmemh("second.txt", mem);
        if (mem[0] !== 8'h56 || mem[1] !== 8'h78) $fatal(1);
        $display("PASS memfile read repeated fallback");
        $finish;
    end
endmodule
