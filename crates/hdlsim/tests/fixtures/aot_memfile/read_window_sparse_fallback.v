`timescale 1ns/1ps
module aot_memfile_read_window_sparse_fallback;
    reg [7:0] mem [0:3];
    initial begin
        $readmemh("window_sparse.txt", mem, 1, 2);
        if (mem[0] !== 8'hxx || mem[1] !== 8'h22 || mem[2] !== 8'h33 || mem[3] !== 8'hxx) $fatal(1);
        $display("read_window_sparse=%h %h %h %h", mem[0], mem[1], mem[2], mem[3]);
        $display("PASS memfile read window sparse fallback");
        $finish;
    end
endmodule
