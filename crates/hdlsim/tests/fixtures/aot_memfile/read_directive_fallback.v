`timescale 1ns/1ps
module aot_memfile_read_directive_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("directive.txt", mem);
        if (mem[0] !== 8'h12 || mem[1] !== 8'h34) $fatal(1);
        $display("PASS memfile read directive fallback");
        $finish;
    end
endmodule
