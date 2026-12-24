`timescale 1ns/1ps
module aot_const_func_overflow;
    function automatic [3:0] add(input reg [3:0] a, input reg [3:0] b);
        add = a + b;
    endfunction
    initial begin
        $display("overflow=%h", add(4'hf, 4'h1));
        $display("PASS const func overflow");
        $finish;
    end
endmodule
