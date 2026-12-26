`timescale 1ns/1ps
module aot_memfile_read_range_window;
    reg [7:0] mem [0:2];
    initial begin
        $readmemh("range_window.txt", mem, 1, 2);
        if (mem[0] !== 8'hxx || mem[1] !== 8'h22 || mem[2] !== 8'h33) $fatal(1);
        $display("PASS memfile read range window");
        $finish;
    end
endmodule
