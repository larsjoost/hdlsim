`timescale 1ns/1ps
module aot_memfile_read_window_binary_fallback;
    reg [7:0] mem [0:3];
    initial begin
        $readmemb("window_binary.txt", mem, 1, 2);
        if (mem[0] !== 8'hxx || mem[1] !== 8'h12 || mem[2] !== 8'h34 || mem[3] !== 8'hxx) $fatal(1);
        $display("read_window_binary=%h %h %h %h", mem[0], mem[1], mem[2], mem[3]);
        $display("PASS memfile read window binary fallback");
        $finish;
    end
endmodule
