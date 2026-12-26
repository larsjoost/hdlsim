`timescale 1ns/1ps
module aot_memfile_read_short;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("short.txt", mem);
        if (mem[0] !== 8'h12 || mem[1] !== 8'hxx) $fatal(1);
        $display("PASS memfile read short");
        $finish;
    end
endmodule
