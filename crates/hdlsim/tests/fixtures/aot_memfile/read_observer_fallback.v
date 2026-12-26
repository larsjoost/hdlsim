`timescale 1ns/1ps
module aot_memfile_read_observer_fallback;
    reg [7:0] mem [0:1];
    reg [7:0] observed;
    initial begin
        $readmemh("read.txt", mem);
    end
    always @(mem[0]) begin
        observed = mem[0];
    end
    initial begin
        #1;
        if (observed !== 8'hxx) $fatal(1);
        $display("PASS memfile read observer fallback");
        $finish;
    end
endmodule
