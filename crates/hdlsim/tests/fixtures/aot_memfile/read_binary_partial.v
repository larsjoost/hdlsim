`timescale 1ns/1ps
module aot_memfile_read_binary_partial;
    reg [7:0] mem [0:2];
    initial begin
        $readmemb("binary_partial.txt", mem);
        if (mem[0] !== 8'h12 || mem[1] !== 8'hxx || mem[2] !== 8'hxx) $fatal(1);
        $display("PASS memfile read binary partial");
        $finish;
    end
endmodule
