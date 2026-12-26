`timescale 1ns/1ps
module aot_memfile_read_empty_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("empty_read.txt", mem);
        if (mem[0] !== 8'hxx || mem[1] !== 8'hxx) $fatal(1);
        $display("read_empty=%h %h", mem[0], mem[1]);
        $display("PASS memfile read empty fallback");
        $finish;
    end
endmodule
