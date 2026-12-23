`timescale 1ns/1ps
module aot_memfile_nba_fallback;
    reg [7:0] mem [0:1];
    initial begin
        mem[0] <= 8'h12;
        mem[1] <= 8'h34;
        #1 $writememh("nba.txt", mem);
        $display("PASS memfile nba fallback");
        $finish;
    end
endmodule
