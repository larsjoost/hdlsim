`timescale 1ns/1ps
module aot_const_func_local_partial;
    function automatic [3:0] partial;
        reg [3:0] tmp;
        begin
            tmp = 4'h0;
            tmp[1:0] = 2'b11;
            partial = tmp;
        end
    endfunction
    initial begin
        $display("local_partial=%h", partial());
        $display("PASS const func local partial");
        $finish;
    end
endmodule
