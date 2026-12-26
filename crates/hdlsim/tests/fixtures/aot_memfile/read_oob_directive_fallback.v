`timescale 1ns/1ps
module aot_memfile_read_oob_directive_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("oob.txt", mem);
        if (mem[0] !== 8'hxx || mem[1] !== 8'hxx) $fatal(1);
        $display("PASS memfile read oob directive fallback");
        $finish;
    end
endmodule
