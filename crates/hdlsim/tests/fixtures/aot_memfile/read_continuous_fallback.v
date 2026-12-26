`timescale 1ns/1ps
module aot_memfile_read_continuous_fallback;
    reg [7:0] mem [0:1];
    wire [7:0] observed;
    assign observed = mem[0];
    initial begin
        $readmemh("read.txt", mem);
    end
    initial begin
        #1;
        if (observed !== 8'h12) $fatal(1);
        $display("PASS memfile read continuous fallback");
        $finish;
    end
endmodule
