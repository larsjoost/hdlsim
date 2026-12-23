`timescale 1ns/1ps
module aot_memfile_nba_zero;
    reg [7:0] mem [0:1];
    initial begin
        mem[0] <= 8'h12;
        mem[1] <= 8'h34;
        #0 $writememh("nba_zero.txt", mem);
        $display("PASS memfile nba zero");
        $finish;
    end
endmodule
