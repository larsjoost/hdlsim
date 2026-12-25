`timescale 1ns/1ps
module aot_const_func_wide_local;
    reg [63:0] value;
    function automatic [3:0] high65(input reg [63:0] value);
        reg [64:0] tmp;
        begin
            tmp = 65'h1_0000_0000_0000_0000 | value;
            high65 = tmp >> 64;
        end
    endfunction
    function automatic [3:0] low65(input reg [63:0] value);
        reg [64:0] tmp;
        begin
            tmp = 65'h1_0000_0000_0000_0000 | value;
            low65 = tmp;
        end
    endfunction
    function automatic [3:0] summarize(input reg [63:0] value);
        summarize = high65(value);
    endfunction
    function automatic [3:0] summarize128(input reg [63:0] value);
        summarize128 = high128(value);
    endfunction
    function automatic [3:0] high128(input reg [63:0] value);
        reg [127:0] tmp;
        begin
            tmp = 128'h8000_0000_0000_0000_0000_0000_0000_0000 | value;
            high128 = tmp >> 127;
        end
    endfunction
    initial begin
        value = 64'h1;
        #1;
        $display("wide_local65=%h", summarize(value));
        $display("wide_local128=%h", summarize128(value));
        $display("wide_local_low=%h", low65(value));
        if (summarize(value) !== 4'h1) $fatal("FAIL wide local 65");
        if (summarize128(value) !== 4'h1) $fatal("FAIL wide local 128");
        if (low65(value) !== 4'h1) $fatal("FAIL wide local truncation");
        value = 64'h3;
        #1;
        if (low65(value) !== 4'h3) $fatal("FAIL wide local low bits");
        $display("PASS const func wide local");
        $finish;
    end
endmodule
