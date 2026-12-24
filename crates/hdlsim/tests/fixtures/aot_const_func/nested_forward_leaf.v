`timescale 1ns/1ps
module aot_const_func_nested_forward_leaf;
    reg [3:0] value = 4'h3;
    function automatic [3:0] outer(input reg [3:0] value);
        outer = later(value);
    endfunction
    function automatic [3:0] later(input reg [3:0] value);
        later = value;
    endfunction
    initial begin
        $display("nested_forward_leaf=%h", outer(value));
        $display("PASS const func nested forward leaf");
        $finish;
    end
endmodule
