`timescale 1ns/1ps
module aot_memfile_read_window_short_fallback;
    reg [7:0] mem [0:1];
    initial begin
        $readmemh("window_short.txt", mem, 0, 1);
        if (mem[0] !== 8'hxx || mem[1] !== 8'h34) $fatal(1);
        $display("read_window_short=%h %h", mem[0], mem[1]);
        $display("PASS memfile read window short fallback");
        $finish;
    end
endmodule
