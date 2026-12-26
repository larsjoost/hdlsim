`timescale 1ns/1ps
module aot_memfile_read_binary_directive;
    reg [7:0] mem [0:1];
    initial begin
        $readmemb("binary_directive.txt", mem);
        if (mem[0] !== 8'h12 || mem[1] !== 8'h34) $fatal(1);
        $display("PASS memfile read binary directive");
        $finish;
    end
endmodule
