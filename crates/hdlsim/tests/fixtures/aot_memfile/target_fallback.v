`timescale 1ns/1ps
module aot_memfile_target_fallback;
    reg [7:0] scalar;
    initial begin
        scalar = 8'h12;
        $writememh("scalar.txt", scalar);
        $display("PASS memfile target fallback");
        $finish;
    end
endmodule
