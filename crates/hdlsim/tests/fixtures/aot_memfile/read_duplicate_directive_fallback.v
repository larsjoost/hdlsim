`timescale 1ns/1ps
module aot_memfile_read_duplicate_directive_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("duplicate.txt", mem);
        if (mem[0] !== 8'h34 || mem[1] !== 8'hxx) $fatal(1);
        $display("read_duplicate_directive=%h %h", mem[0], mem[1]);
        $display("PASS memfile read duplicate directive fallback");
        $finish;
    end
endmodule
