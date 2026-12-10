-- Bug-spec fixture 30: user-package record operators over constant
-- array-element field selects.
--
-- Rule (LRM 1076.2-1996 std math-complex shape, re-derived with invented
-- names): a user-declared infix "*" on a record type computes the complex
-- product for ANY operand form — plain constants, aggregate literals,
-- variables, and field selects of a constant array element alike. The
-- operand's form must not change the operator's result.
--
-- Reference simulator output:
--   CON=7.000000e+00,1.000000e+00
--   LIT=1.250000e+01,0.000000e+00
--   VAR=9.801000e-01,0.000000e+00
--   DIR=9.801000e-01,0.000000e+00
--   ARR=4.100000e-01,-1.100000e-01
--
-- Current hdlsim output:
--   DIR=0.000000e+00,0.000000e+00  -- named "*" call on constant array
--                                  -- element field selects returns zero
--   ARR=0.000000e+00,-7.156841e+24 -- infix "*" on the same operand form
--                                  -- lowers to a native op on packed bits

PACKAGE pkg2_pkg IS
  TYPE cplx IS RECORD
    re : real;
    im : real;
  END RECORD;
  FUNCTION "*" (l : cplx; r : cplx) RETURN cplx;
END PACKAGE pkg2_pkg;
