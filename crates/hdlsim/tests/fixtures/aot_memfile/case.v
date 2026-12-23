`timescale 1ns/1ps
module aot_memfile_case;
    reg [7:0] mem [0:1];
    reg [1:0] select = 2'd2;
    initial begin
        case (select)
            0: begin mem[0] = 8'h10; mem[1] = 8'h11; end
            1: begin mem[0] = 8'h20; mem[1] = 8'h21; end
            default: begin mem[0] = 8'h30; mem[1] = 8'h31; end
        endcase
        $writememh("case.txt", mem);
        $display("PASS memfile case");
        $finish;
    end
endmodule
