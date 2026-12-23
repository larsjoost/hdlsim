`timescale 1ns/1ps
module aot_memfile_scope_child;
    reg [7:0] mem [0:1];
    initial begin
        mem[0] = 8'h12;
        mem[1] = 8'h34;
        $writememh("missing/out.txt", mem);
        $display("PASS memfile scope");
    end
endmodule
module aot_memfile_scope;
    aot_memfile_scope_child child();
    initial begin
        #1 $finish;
    end
endmodule
