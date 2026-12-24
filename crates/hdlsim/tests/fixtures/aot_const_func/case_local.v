`timescale 1ns/1ps
module aot_const_func_case_local;
    function automatic [3:0] classify(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            tmp = value & 4'h3;
            case (tmp)
                4'h0: tmp = 4'h1;
                4'h1: tmp = tmp | 4'h8;
                default: tmp = 4'hf;
            endcase
            classify = tmp;
        end
    endfunction
    initial begin
        $display("class=%h%h%h", classify(4'h0), classify(4'h1), classify(4'h2));
        $display("PASS const func case local");
        $finish;
    end
endmodule
