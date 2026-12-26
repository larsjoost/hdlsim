`timescale 1ns/1ps
module aot_memfile_read_cache;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("read.txt", mem);
        $display("read_cache=%h %h", mem[0], mem[1]);
        $display("PASS memfile read cache");
        $finish;
    end
endmodule
