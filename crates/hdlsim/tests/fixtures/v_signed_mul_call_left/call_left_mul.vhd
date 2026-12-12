-- Signed multiply with a user-declared function-call expression as the
-- left operand must honor operand signedness (invented names, fresh
-- from ieee.std_logic_arith / LRM operator semantics).
--
-- Rule: for the std_logic_arith "*" (L, R : signed) RETURN signed, both
-- operands are SIGNED values; the product is the two's-complement
-- product regardless of how the operand expressions are written
-- (variable name, user-declared function call, or a multiply inside an
-- operator overload reading record fields), and the middle slice of the
-- 2N-bit product equals (L*R) shifted.
--
-- Expected (Questa 2021.4, all rows): R1=true R2=true R3=true R4=true
-- R5=true R6=true R7=true R8=true CALL_LEFT_MUL_DONE.
--
-- hdlsim currently performs the multiply of the LEFT operand's bit
-- pattern as if UNSIGNED when the left operand's value comes from a
-- user-declared function return or a record-formal field: R4 (a wrapper
-- function returning conv_signed(-0.9...), times a variable) and R5
-- (a fixed-point phase chain with call-expression operands) yield
-- +1437404 / +2.691590e-01 in the middle slice instead of -240316 /
-- -4.500002e-02, and R8 (the record-overload multiply, the census
-- shape) fails the same way. Controls: R1 (variable times variable),
-- R2 (a builtin conv_signed call on the left — the builtin path is
-- clean), R3 (a user call on the RIGHT), R6 (the same phase chain via
-- variables) and R7 (the positive phase chain) are correct.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;
USE ieee.math_real.ALL;

ENTITY call_left_mul IS
END ENTITY call_left_mul;

ARCHITECTURE sim OF call_left_mul IS
  CONSTANT C_WIDTH : integer := 25;

  -- Fixed-point phase code: gain 2**24/pi per radian, N-bit signed.
  FUNCTION phase_code (
    radians : real)
    RETURN signed IS
  BEGIN
    RETURN conv_signed(integer(radians / MATH_PI * real(2 ** 24)), C_WIDTH);
  END FUNCTION phase_code;

  -- Normalized-fraction code: gain 2**23 per unit turn.
  FUNCTION turn_code (
    frac : real)
    RETURN signed IS
  BEGIN
    RETURN conv_signed(integer(frac * real(2 ** 23)), C_WIDTH);
  END FUNCTION turn_code;

  -- Inverse of phase_code.
  FUNCTION code_phase (
    code : signed)
    RETURN real IS
  BEGIN
    RETURN MATH_PI * real(conv_integer(code)) / real(2 ** 24);
  END FUNCTION code_phase;

  -- Middle slice of a 2N-bit product, read as an N-bit signed integer.
  FUNCTION prod_mid (
    p : signed(0 TO 2 * C_WIDTH - 1))
    RETURN integer IS
  BEGIN
    RETURN conv_integer(p(2 TO C_WIDTH + 1));
  END FUNCTION prod_mid;

  -- The tb-shaped record wrapper: a multiply that slices the product.
  TYPE phase_rec_t IS RECORD
    data : signed(0 TO C_WIDTH - 1);
  END RECORD phase_rec_t;

  FUNCTION "*" (
    l, r : phase_rec_t)
    RETURN phase_rec_t IS
    VARIABLE x : signed(0 TO 2 * C_WIDTH - 1);
  BEGIN
    x := l.data * r.data;
    RETURN phase_rec_t'(data => x(2 TO C_WIDTH + 1));
  END FUNCTION "*";
BEGIN

  main : PROCESS
    VARIABLE a_v    : signed(0 TO C_WIDTH - 1);
    VARIABLE b_v    : signed(0 TO C_WIDTH - 1);
    VARIABLE p_v    : signed(0 TO 2 * C_WIDTH - 1);
    VARIABLE mid_v  : signed(0 TO C_WIDTH - 1);
    VARIABLE rec_l  : phase_rec_t;
    VARIABLE rec_r  : phase_rec_t;
    VARIABLE rec_p  : phase_rec_t;
  BEGIN
    b_v := conv_signed(419430, C_WIDTH);

    -- R1 control: variable times variable -> mid -240316
    a_v := conv_signed(-4806318, C_WIDTH);
    p_v := a_v * b_v;
    REPORT "R1=" & boolean'image(prod_mid(p_v) = -240316);

    -- R2: function-call expression on the left (RED)
    p_v := conv_signed(-4806318, C_WIDTH) * b_v;
    REPORT "R2=" & boolean'image(prod_mid(p_v) = -240316);

    -- R3 control: function-call expression on the right
    p_v := a_v * conv_signed(419430, C_WIDTH);
    REPORT "R3=" & boolean'image(prod_mid(p_v) = -240316);

    -- R4: wrapper function call on the left (RED)
    p_v := phase_code(-0.9) * b_v;
    REPORT "R4=" & boolean'image(prod_mid(p_v) = -240316);

    -- R5: the phase chain with a call-expression left operand (RED)
    p_v := phase_code(-0.9) * turn_code(0.05);
    REPORT "R5=" & boolean'image(ABS(code_phase(p_v(2 TO C_WIDTH + 1)) + 0.045) < 1.0e-4);

    -- R6 control: the same phase chain via variables
    a_v := phase_code(-0.9);
    b_v := turn_code(0.05);
    p_v := a_v * b_v;
    REPORT "R6=" & boolean'image(ABS(code_phase(p_v(2 TO C_WIDTH + 1)) + 0.045) < 1.0e-4);

    -- R7 control: positive phase chain, call-expression left operand
    p_v := phase_code(0.9) * turn_code(0.05);
    REPORT "R7=" & boolean'image(ABS(code_phase(p_v(2 TO C_WIDTH + 1)) - 0.045) < 1.0e-4);

    -- R8: the record-wrapper multiply (the tb's shape), variables
    rec_l.data := phase_code(-0.9);
    rec_r.data := turn_code(0.05);
    rec_p := rec_l * rec_r;
    REPORT "R8=" & boolean'image(ABS(code_phase(rec_p.data) + 0.045) < 1.0e-4);

    REPORT "CALL_LEFT_MUL_DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE sim;
