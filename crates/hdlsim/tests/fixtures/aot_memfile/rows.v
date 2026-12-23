`timescale 1ns/1ps
module aot_memfile_rows;
    reg [3:0] mem [0:9];
    initial begin
        mem[0] = 4'd0;
        mem[1] = 4'd1;
        mem[2] = 4'd2;
        mem[3] = 4'd3;
        mem[4] = 4'd4;
        mem[5] = 4'd5;
        mem[6] = 4'd6;
        mem[7] = 4'd7;
        mem[8] = 4'd8;
        mem[9] = 4'd9;
        $writememh("rows.txt", mem);
        $display("PASS memfile rows");
        $finish;
    end
endmodule
