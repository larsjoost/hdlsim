`timescale 1ns/1ps
module aot_memfile_multidriver_fallback;
    reg [7:0] mem [0:1];
    initial begin
        mem[0] = 8'h12;
        $writememh("multidriver.txt", mem);
        $display("PASS memfile multidriver fallback");
        $finish;
    end
    initial begin
        mem[1] = 8'h34;
    end
endmodule
