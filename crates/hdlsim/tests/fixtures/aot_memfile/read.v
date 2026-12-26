`timescale 1ns/1ps
module aot_memfile_read;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("read.txt", mem);
        if (mem[0] !== 8'h12 || mem[1] !== 8'h34) $fatal(1);
        $display("PASS memfile read");
        $finish;
    end
endmodule
