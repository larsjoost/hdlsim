`timescale 1ns/1ps
module aot_memfile_partial_fallback;
    reg [7:0] mem [0:1];
    reg select = 1'b0;
    initial begin
        if (select) begin
            mem[0] = 8'h12;
            mem[1] = 8'h34;
        end else begin
            mem[0] = 8'h56;
        end
        $writememh("partial.txt", mem);
        $display("PASS memfile partial fallback");
        $finish;
    end
endmodule
