`timescale 1ns/1ps
module aot_memfile_read_sparse_partial_fallback;
    reg [7:0] mem [0:2];
    initial begin
        $readmemh("sparse_partial.txt", mem);
        if (mem[0] !== 8'hxx || mem[1] !== 8'hxx || mem[2] !== 8'h34) $fatal(1);
        $display("read_sparse_partial=%h %h %h", mem[0], mem[1], mem[2]);
        $display("PASS memfile read sparse partial fallback");
        $finish;
    end
endmodule
