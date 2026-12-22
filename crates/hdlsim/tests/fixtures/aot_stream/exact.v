`timescale 1ns/1ps
module aot_stream_exact;
    reg [7:0] data = 8'hc2;
    reg [7:0] bits;
    reg [7:0] pairs;
    reg [7:0] nibbles;
    reg [7:0] errors = 0;
    wire [7:0] source;
    wire [7:0] concurrent_pairs;
    assign concurrent_pairs = {<<2{source}};
    assign source = data;
    initial begin
        #1;
        bits = {<<{data}};
        pairs = {<<2{data}};
        nibbles = {<<4{data}};
        if (bits !== 8'h43) begin $display("FAIL stream bits got=%h", bits); errors = errors + 1; end
        if (pairs !== 8'h83) begin $display("FAIL stream pairs got=%h", pairs); errors = errors + 1; end
        if (nibbles !== 8'h2c) begin $display("FAIL stream nibbles got=%h", nibbles); errors = errors + 1; end
        if (concurrent_pairs !== 8'h83) begin $display("FAIL stream concurrent initial got=%h", concurrent_pairs); errors = errors + 1; end
        data = 8'h29;
        #1;
        if (concurrent_pairs !== 8'h68) begin $display("FAIL stream concurrent update got=%h", concurrent_pairs); errors = errors + 1; end
        if (errors == 0) $display("PASS stream exact");
        $finish;
    end
endmodule
