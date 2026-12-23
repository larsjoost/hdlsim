`timescale 1ns/1ps
module aot_memfile_write;
    reg [7:0] mem [0:7];
    reg [4:0] narrow [0:2];
    initial begin
        mem[0] = 8'd0;
        mem[1] = 8'd17;
        mem[2] = 8'd34;
        mem[3] = 8'd51;
        mem[4] = 8'd68;
        mem[5] = 8'd85;
        mem[6] = 8'd102;
        mem[7] = 8'd119;
        narrow[0] = 5'd1;
        narrow[1] = 5'd2;
        narrow[2] = 5'd3;
        $writememh("full.txt", mem);
        $writememh("tail.txt", mem, 5, 7);
        $writememb("binary.txt", mem, 2, 4);
        $writememh("narrow.txt", narrow);
        $writememh("empty.txt", mem, 7, 2);
        $display("PASS memfile write");
        $finish;
    end
endmodule
