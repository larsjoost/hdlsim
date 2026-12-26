`timescale 1ns/1ps
module aot_const_func_wide_return_expr;
    reg [63:0] value;
    reg [3:0] result;
    wire [64:0] continuous_value;
    assign continuous_value = extend65(value);
    function automatic [3:0] low65(input reg [64:0] value);
        low65 = value;
    endfunction
    function automatic [64:0] forward65(input reg [63:0] value);
        forward65 = extend65(value);
    endfunction
    function automatic [64:0] extend65(input reg [63:0] value);
        extend65 = 65'h1_0000_0000_0000_0000 | value;
    endfunction
    function automatic [127:0] extend128(input reg [63:0] value);
        extend128 = 128'h8000_0000_0000_0000_0000_0000_0000_0000 | value;
    endfunction
    function automatic [3:0] nested_high(input reg [63:0] value);
        nested_high = extend65(value) >> 64;
    endfunction
    initial begin
        value = 64'h1;
        #1;
        result = forward65(value) >> 64;
        $display("wide_return65=%h", result);
        if (result !== 4'h1) $fatal("FAIL wide return 65");
        result = extend128(value) >> 127;
        $display("wide_return128=%h", result);
        if (result !== 4'h1) $fatal("FAIL wide return 128");
        result = nested_high(value);
        $display("wide_return_nested=%h", result);
        if (result !== 4'h1) $fatal("FAIL nested wide return");
        result = continuous_value >> 64;
        $display("wide_return_cont=%h", result);
        if (result !== 4'h1) $fatal("FAIL continuous wide return");
        result = low65(extend65(value) ^ 65'h1);
        $display("wide_return_arg=%h", result);
        if (result !== 4'h0) $fatal("FAIL wide return argument");
        $display("PASS const func wide return expr");
        $finish;
    end
endmodule
