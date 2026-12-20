`timescale 1ns/1ps
module dynamic_lhs;
    reg [15:0] data = 0;
    reg [3:0] nib = 4'hA;
    reg [7:0] errors = 0;
    integer i;
    integer j = 4;
    reg [3:0] cont_nib = 4'hA;
    wire [15:0] cont_data;
    assign cont_data[j +: 4] = cont_nib;
    initial begin
        i = 4;
        #1;
        data[i +: 4] = nib;
        #1;
        if (data !== 16'h00A0) begin $display("FAIL dynamic lhs first data=%h", data); errors = errors + 1; end
        if (cont_data[7:4] !== 4'hA) begin $display("FAIL continuous dynamic lhs first got=%h", cont_data[7:4]); errors = errors + 1; end
        i = 8;
        nib = 4'h5;
        j = 8;
        cont_nib = 4'h5;
        #1;
        data[i +: 4] = nib;
        #1;
        if (data !== 16'h05A0) begin $display("FAIL dynamic lhs second data=%h", data); errors = errors + 1; end
        if (cont_data[11:8] !== 4'h5) begin $display("FAIL continuous dynamic lhs second got=%h", cont_data[11:8]); errors = errors + 1; end
        i = 12;
        nib = 4'hF;
        #1;
        data[i +: 4] <= nib;
        #1;
        if (data !== 16'hF5A0) begin $display("FAIL dynamic lhs nba data=%h", data); errors = errors + 1; end
        i = 16;
        nib = 4'h0;
        #1;
        data[i +: 4] = nib;
        #1;
        if (data !== 16'hF5A0) begin $display("FAIL dynamic lhs drop data=%h", data); errors = errors + 1; end
        i = 13;
        #1;
        data[i +: 4] = nib;
        #1;
        if (data !== 16'h15A0) begin $display("FAIL dynamic lhs partial clamp data=%h", data); errors = errors + 1; end
        i = -1;
        nib = 4'hF;
        #1;
        data[i +: 4] = nib;
        #1;
        if (data !== 16'h15A4) begin $display("FAIL dynamic lhs negative data=%h", data); errors = errors + 1; end
        if (errors == 0) $display("PASS dynamic lhs");
        else $display("FAIL dynamic lhs count=%0d", errors);
        $finish;
    end
endmodule
