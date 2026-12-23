`timescale 1ns/1ps
module aot_memfile_error;
    reg [7:0] mem [0:1];
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        $writememh("missing/out.txt", mem);
        $display("PASS memfile error");
        $finish;
    end
endmodule
