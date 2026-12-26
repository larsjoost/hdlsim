`timescale 1ns/1ps
module aot_memfile_read_wide128;
    reg [127:0] mem [0:0];
    initial begin
        $readmemh("wide128.txt", mem);
        if (mem[0] !== 128'h8000_0000_0000_0000_0000_0000_0000_0001) $fatal(1);
        $display("PASS memfile read wide128");
        $finish;
    end
endmodule
