`timescale 1ns/1ps
module aot_memfile_read_window_extra_fallback;
    reg [7:0] mem [0:3];
    initial begin
        $readmemh("window_extra.txt", mem, 1, 2);
        if (mem[0] !== 8'hxx || mem[1] !== 8'h22 || mem[2] !== 8'h33 || mem[3] !== 8'hxx) $fatal(1);
        $display("PASS memfile read window extra fallback");
        $finish;
    end
endmodule
