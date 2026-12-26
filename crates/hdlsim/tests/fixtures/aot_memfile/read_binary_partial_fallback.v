`timescale 1ns/1ps
module aot_memfile_read_binary_partial_fallback;
    reg [7:0] mem [0:2];
    initial begin
        $readmemb("binary_partial.txt", mem);
        if (mem[0] !== 8'h12 || mem[1] !== 8'hxx || mem[2] !== 8'hxx) $fatal(1);
        $display("read_binary_partial=%h %h %h", mem[0], mem[1], mem[2]);
        $display("PASS memfile read binary partial fallback");
        $finish;
    end
endmodule
