// Regression fixture v_sv_enum_gen_scope: declarations inside a generate
// branch must behave like ordinary module items.
//
// Two facets (IEEE 1800-2017):
//   1. An attribute specification (A.1.5, 5.12) attaches to the declaration
//      it precedes — it is not a module item and must not surface as one,
//      in a generate branch any more than at module level.
//   2. An inline `enum` type in a variable declaration (6.19) declares its
//      labels as constants of the enclosing scope; uses and declaration
//      share the generate-block scope here, so unqualified label references
//      resolve.
//
// Questa 2021.4 ground truth (see v_sv_enum_gen_scope.rs):
//   EGS state=0, EGS tick=0, exit 0, "Errors: 0, Warnings: 0".
//
// Current hdlsim output (both before and after the #405 scope fixes):
//   error[E0401]: unsupported module item StrLiteral   (the attribute value)
//   error[E0401]: unknown identifier 'EGS_IN' / 'EGS_OUT'  (the labels)

module fx_egs (input wire clk_i);
  reg [2:0] tick = 0;

  generate
    if (1) begin : g_egs
      (* fsm_safe_state = "default_state" *) enum logic [2:0] {EGS_IDLE = 3'b000, EGS_IN = 3'b010, EGS_OUT = 3'b111} curr_state = EGS_IDLE, next_state = EGS_IDLE;

      always @(*) begin
        case (curr_state)
          EGS_IDLE: next_state = EGS_IN;
          EGS_IN:   next_state = EGS_OUT;
          EGS_OUT:  next_state = EGS_IDLE;
          default:  next_state = EGS_IDLE;
        endcase
      end

      always @(posedge clk_i) begin
        curr_state <= next_state;
        tick <= tick + 1;
      end

      initial #1 $display("EGS state=%0d", curr_state);
    end : g_egs
  endgenerate

  initial #1 $display("EGS tick=%0d", tick);
endmodule

module tb;
  reg clk_i = 0;
  fx_egs u(.clk_i(clk_i));
  initial #2 $finish;
endmodule
