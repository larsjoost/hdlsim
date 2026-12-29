`timescale 1ns/1ps
module aot_const_func_unbounded_recursion;
    function automatic [3:0] spin(input reg [3:0] value);
        begin
            spin = spin(value + 1'b1);
        end
    endfunction
    initial begin
        $display("unbounded=%h", spin(4'd0));
        $finish;
    end
endmodule
