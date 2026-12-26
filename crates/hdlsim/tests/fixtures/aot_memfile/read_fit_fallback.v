`timescale 1ns/1ps
module aot_memfile_read_fit_fallback;
    reg [4:0] mem [0:0];
    initial begin
        $readmemh("fit.txt", mem);
        if (mem[0] !== 5'h00) $fatal(1);
        $display("PASS memfile read fit fallback");
        $finish;
    end
endmodule
