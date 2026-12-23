`timescale 1ns/1ps
module aot_memfile_nba_immediate_fallback;
    reg [7:0] mem [0:1];
    initial begin
        mem[0] <= 8'h12;
        mem[1] <= 8'h34;
        $writememh("nba_immediate.txt", mem);
        $display("PASS memfile nba immediate fallback");
        $finish;
    end
endmodule
