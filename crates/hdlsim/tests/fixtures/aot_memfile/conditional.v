`timescale 1ns/1ps
module aot_memfile_conditional;
    reg [7:0] mem [0:1];
    reg select = 1'b0;
    initial begin
        if (select) begin
            mem[0] = 8'h12;
            mem[1] = 8'h34;
        end else begin
            mem[0] = 8'h56;
            mem[1] = 8'h78;
        end
        $writememh("conditional.txt", mem);
        $display("PASS memfile conditional");
        $finish;
    end
endmodule
