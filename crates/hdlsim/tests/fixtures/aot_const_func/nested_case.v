`timescale 1ns/1ps
module aot_const_func_nested_case;
    reg [3:0] zero = 4'h0;
    reg [3:0] one = 4'h1;
    function automatic [3:0] id4(input reg [3:0] value);
        id4 = value;
    endfunction
    function automatic [3:0] choose(input reg [3:0] value);
        begin
            case (id4(value))
                4'h0: choose = 4'h5;
                default: choose = id4(value) + 4'h1;
            endcase
        end
    endfunction
    initial begin
        $display("nested_case=%h %h", choose(zero), choose(one));
        $display("PASS const func nested case");
        $finish;
    end
endmodule
