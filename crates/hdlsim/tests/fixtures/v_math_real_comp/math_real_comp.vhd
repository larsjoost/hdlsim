-- ieee.math_real completeness probe (invented names, fresh from IEEE 1076.2).
--
-- Rule (IEEE 1076.2-1996 ieee.math_real): the package declares the real
-- math functions ARCTANH, ROUND and TRUNC alongside ARCTAN, CEIL and
-- LOG2, and a simulator must evaluate all of them:
--   ARCTANH(X) = 0.5 * ln((1.0 + X) / (1.0 - X))   for |X| < 1
--   ARCTANH(0.0) = 0.0
--   ROUND(X) rounds half away from zero
--   TRUNC(X) drops the fractional part toward zero
--
-- Expected (Questa 2021.4, all rows): R1=true R2=true R3=true R4=true
-- R5=true R6=true R7=true R8=true R9=true R10=true R11=true.
--
-- Rows R8, R9 and R10 are verified-clean controls (ARCTAN, CEIL, LOG2
-- already evaluate); every other row currently prints x (unknown) because
-- hdlsim's embedded ieee.math_real subset neither declares nor evaluates
-- ARCTANH, ROUND and TRUNC — the calls resolve at runtime to unknown (X).
LIBRARY ieee;
USE ieee.math_real.ALL;

ENTITY math_real_comp IS
END ENTITY math_real_comp;

ARCHITECTURE sim OF math_real_comp IS

  -- 0.5 * ln(3.0)
  CONSTANT C_ATANH_HALF : real := 0.5493061443340548;
  -- arctan(0.5)
  CONSTANT C_ATAN_HALF : real := 0.4636476090008061;

  -- Tight tolerance for the rows under test (f64-exact references);
  -- looser for the controls, whose point is evaluation, not precision
  -- (the reference simulator's ARCTAN/LOG2 differ in the last f64 digits).
  FUNCTION row (
    x : real;
    e : real)
    RETURN boolean IS
  BEGIN
    RETURN ABS(x - e) < 0.5e-9;
  END FUNCTION row;

  FUNCTION row_loose (
    x : real;
    e : real)
    RETURN boolean IS
  BEGIN
    RETURN ABS(x - e) < 1.0e-8;
  END FUNCTION row_loose;

BEGIN

  main : PROCESS
  BEGIN
    REPORT "R1=" & boolean'image(row(ARCTANH(0.5), C_ATANH_HALF));
    REPORT "R2=" & boolean'image(row(ARCTANH(-0.5), -C_ATANH_HALF));
    REPORT "R3=" & boolean'image(ARCTANH(0.0) = 0.0);
    REPORT "R4=" & boolean'image(ROUND(2.5) = 3.0);
    REPORT "R5=" & boolean'image(ROUND(-2.5) = -3.0);
    REPORT "R6=" & boolean'image(TRUNC(2.9) = 2.0);
    REPORT "R7=" & boolean'image(TRUNC(-2.9) = -2.0);
    REPORT "R8=" & boolean'image(row_loose(ARCTAN(0.5), C_ATAN_HALF));
    REPORT "R9=" & boolean'image(CEIL(-2.1) = -2.0);
    REPORT "R10=" & boolean'image(row_loose(LOG2(8.0), 3.0));
    -- The design-shape composition: a fixed-point phase constant built
    -- from ARCTANH at elaboration time.
    REPORT "R11=" & boolean'image(integer(ARCTANH(0.5) / MATH_PI * (2.0 ** 24)) = 2933489);
    REPORT "MATH_COMP_DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE sim;
