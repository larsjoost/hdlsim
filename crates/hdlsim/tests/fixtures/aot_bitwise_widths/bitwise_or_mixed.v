`timescale 1ns/1ps
module bitwise_or_mixed;
    reg [7:0] y;
    reg [7:0] and_known;
    reg [7:0] nested;
    initial begin
        y = 4'h5 | 8'hf0;
        and_known = 4'h5 & 8'h01;
        nested = (4'h5 | 8'hf0) ^ 8'hff;
        $display("y=%h and=%h nested=%h", y, and_known, nested);
        $finish;
    end
endmodule
