`timescale 1ns/1ps
module aot_memfile_name_fallback;
    reg [7:0] mem [0:1];
    reg [8*8-1:0] fname = "dynamic";
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        $writememh(fname, mem);
        $display("PASS memfile name fallback");
        $finish;
    end
endmodule
