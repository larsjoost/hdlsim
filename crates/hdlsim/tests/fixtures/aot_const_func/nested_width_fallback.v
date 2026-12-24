`timescale 1ns/1ps
module aot_const_func_nested_width_fallback;
    function automatic [3:0] id4(input reg [3:0] value);
        id4 = value;
    endfunction
    function automatic [3:0] outer(input reg [7:0] value);
        outer = id4(value);
    endfunction
    initial begin
        $display("nested_width=%h", outer(8'hff));
        $display("PASS const func nested width fallback");
        $finish;
    end
endmodule
