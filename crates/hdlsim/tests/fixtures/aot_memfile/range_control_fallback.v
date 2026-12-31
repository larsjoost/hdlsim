`timescale 1ns/1ps
module aot_memfile_range_control_fallback;
    reg [7:0] mem [0:1];
    integer finish;
    reg select = 1'b1;
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        if (select) finish = 1;
        else finish = 0;
        $writememh("control_range.txt", mem, 0, finish);
        $display("PASS memfile range control fallback");
        $finish;
    end
endmodule
