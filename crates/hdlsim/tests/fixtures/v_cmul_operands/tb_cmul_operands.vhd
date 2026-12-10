-- Bug-spec fixture 24: infix "*" over complex operands that are not plain
-- variable slots (aggregate literals, constants).
--
-- Rule (LRM 1076.2, ieee.math_complex): the "*" operator on the complex
-- type must compute (re1*re2 - im1*im2, re1*im2 + im2*re1) for ANY operand
-- form — variables, aggregate literals, or constants. The operand's form
-- must not change the operator's result.
--
-- Reference simulator output:
--   AGG_D=1.250000e+01,0.000000e+00  (literal * literal)
--   ABS_AGG=1.250000e+01
--   ARR_D=1.250000e+01,0.000000e+00  (constant array field selects)
--
-- Current hdlsim output:
--   AGG_D=x,x      -- the multiply lowers to a native op on the packed
--                  -- record bits and produces 'x' for aggregate operands
--   ABS_AGG=x
--   ARR_D=x,x      -- same for field selects of a constant array element

LIBRARY ieee;
USE ieee.math_complex.ALL;
USE ieee.math_real.ALL;
USE std.textio.ALL;

ENTITY tb_cmul_operands IS
END ENTITY tb_cmul_operands;

ARCHITECTURE sim OF tb_cmul_operands IS
  CONSTANT C_CA : complex := complex'(1.5, -2.0);
  CONSTANT C_CB : complex := complex'(3.0, 4.0);

  TYPE cvec_t IS ARRAY (natural RANGE <>) OF complex;
  CONSTANT C_VECT : cvec_t(0 TO 1) :=
    (0 => complex'(1.5, -2.0), 1 => complex'(3.0, 4.0));
BEGIN

  check : PROCESS
    VARIABLE d, cd, ad : complex;
  BEGIN
    d := complex'(1.5, -2.0) * complex'(3.0, 4.0);
    REPORT "AGG_D=" & real'image(d.re) & "," & real'image(d.im);
    REPORT "ABS_AGG=" & real'image(ABS d);
    ad := C_VECT(0) * C_VECT(1);
    REPORT "ARR_D=" & real'image(ad.re) & "," & real'image(ad.im);
    WAIT;
  END PROCESS check;

END ARCHITECTURE sim;
