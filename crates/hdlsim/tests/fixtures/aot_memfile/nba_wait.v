`timescale 1ns/1ps
module aot_memfile_nba_wait;
    reg [7:0] mem [0:1];
    reg clk = 1'b0;
    initial begin
        mem[0] <= 8'h12;
        mem[1] <= 8'h34;
        wait (clk);
        $writememh("nba_wait.txt", mem);
        $display("PASS memfile nba wait");
        $finish;
    end
    initial begin
        #1 clk = 1'b1;
    end
endmodule
