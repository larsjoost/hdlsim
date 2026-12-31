`timescale 1ns/1ps
module aot_memfile_range_nba_fallback;
    reg [7:0] mem [0:1];
    integer finish;
    integer initialized = 0;
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        finish <= 1;
        #1 $writememh("nba_range.txt", mem, 0, finish);
        initialized <= 1;
        $writememh("nba_initialized_immediate.txt", mem, 0, initialized);
        #1 $writememh("nba_initialized_delayed.txt", mem, 0, initialized);
        $display("PASS memfile range nba fallback");
        $finish;
    end
endmodule
