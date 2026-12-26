`timescale 1ns/1ps
module aot_memfile_read_wide65;
    reg [64:0] mem [0:0];
    initial begin
        $readmemh("wide65.txt", mem);
        if (mem[0] !== 65'h1_0000_0000_0000_0001) $fatal(1);
        $display("PASS memfile read wide65");
        $finish;
    end
endmodule
