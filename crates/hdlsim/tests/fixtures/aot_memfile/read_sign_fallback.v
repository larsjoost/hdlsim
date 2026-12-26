`timescale 1ns/1ps
module aot_memfile_read_sign_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("sign.txt", mem);
        if (mem[0] !== 8'h01 || mem[1] !== 8'h34) $fatal(1);
        $display("PASS memfile read sign fallback");
        $finish;
    end
endmodule
