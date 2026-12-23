`timescale 1ns/1ps
module aot_memfile_range_expr_fallback;
    reg [7:0] mem [0:1];
    integer finish;
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        finish = 1;
        $writememh("expr_range.txt", mem, 0, finish + 0);
        $display("PASS memfile range expr fallback");
        $finish;
    end
endmodule
