`timescale 1ns/1ps
module aot_memfile_range_window;
    reg [7:0] mem [0:3];
    integer start;
    integer finish;
    initial begin
        mem[0] = 8'h10;
        mem[1] = 8'h11;
        mem[2] = 8'h22;
        mem[3] = 8'h33;
        start = 1;
        finish = 2;
        $writememh("window.txt", mem, start, finish);
        $display("PASS memfile range window");
        $finish;
    end
endmodule
