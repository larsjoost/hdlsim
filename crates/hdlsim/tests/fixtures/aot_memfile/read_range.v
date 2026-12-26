`timescale 1ns/1ps
module aot_memfile_read_range;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("read.txt", mem, 0, 1);
        if (mem[0] !== 8'h12 || mem[1] !== 8'h34) $fatal(1);
        $display("PASS memfile read range");
        $finish;
    end
endmodule
