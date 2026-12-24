`timescale 1ns/1ps
module aot_const_func_local_reassign;
    function automatic [3:0] reassign(input reg [3:0] value);
        reg [3:0] tmp;
        reg [3:0] copy;
        begin
            tmp = value + 4'h1;
            tmp = tmp ^ 4'hf;
            copy = tmp;
            reassign = copy;
        end
    endfunction
    initial begin
        $display("reassign=%h", reassign(4'h3));
        $display("PASS const func local reassign");
        $finish;
    end
endmodule
