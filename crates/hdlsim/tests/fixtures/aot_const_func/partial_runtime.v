`timescale 1ns/1ps
module aot_const_func_partial_runtime;
    reg [3:0] value = 4'h4;
    function automatic [3:0] partial(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            tmp = value;
            tmp[1:0] = 2'b11;
            tmp[3] = 1'b1;
            partial = tmp;
        end
    endfunction
    initial begin
        $display("partial_runtime=%h", partial(value));
        $display("PASS const func partial runtime");
        $finish;
    end
endmodule
