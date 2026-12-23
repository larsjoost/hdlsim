`timescale 1ns/1ps
module aot_memfile_nba_delay;
    reg [7:0] mem [0:1];
    initial begin
        mem[0] <= 8'h12;
        mem[1] <= 8'h34;
        #1 $writememh("nba_delay.txt", mem);
        $display("PASS memfile nba delay");
        $finish;
    end
endmodule
