`timescale 1ns/1ps
module aot_memfile_read_multidriver_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("read.txt", mem);
    end
    initial begin
        mem[0] = 8'h00;
    end
    initial begin
        #1;
        if (mem[1] !== 8'h34) $fatal(1);
        $display("PASS memfile read multidriver fallback");
        $finish;
    end
endmodule
