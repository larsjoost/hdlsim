-- EXPECTED-RED fixture: a real type conversion (integer -> real) must
-- convert the INTEGER VALUE, not the operand's raw bit pattern.
--
-- Rule (IEEE 1076-1993/2008 std.standard REAL(integer) type
-- conversion): real(expr) converts the current integer value of expr to
-- the mathematically equal real number. A negative value converts to a
-- negative real — never to the unsigned reinterpretation of the
-- operand's storage, and never to raw memory contents.
--
-- Red rows (hdlsim): converting a NEGATIVE integer that is not a plain
-- name produces 2**64 + value (the two's-complement bit pattern read as
-- unsigned, e.g. real(-100 * 10) = 1.844674e+19 where the true value is
-- -1.0e+03):
--   R1  real(v * 10) with variable v = -1000 — want -1.000000e+04
--   R2  real(-100 * 10), a constant expression — want -1.000000e+03
-- Control rows:
--   R3  real(-1000), a literal — works today
--   R4  real(v) with variable v = -1000 — works today
--   R5  real(i) with loop variable i = -100 — works today
--   R6  real(i * 10) with loop variable i = 101 (positive) — works
--       today
--
-- Reference (Questa 2021.4, same fixture): all rows pass,
-- REAL_NEG_CONV_DONE, 0 errors.
--
-- Census context: tb_float_sin drives its sweep with
-- `y <= real(i * G_FREQUENCY) * MATH_PI / real(C_NUMBER_OF_TESTS/2)`;
-- every negative sweep value evaluates to the same 5.795216e+17 garbage
-- (one deduplicated event instead of ~100 distinct samples), so the
-- DUT's phase input collapses and the sin/cos/taylor-family residual
-- asserts fire on the corrupted drive. The arithmetic itself is
-- correct — only the conversion of the negative product is wrong.

ENTITY real_neg_conv_probe IS
END ENTITY;

ARCHITECTURE sim OF real_neg_conv_probe IS
  CONSTANT G : integer := 10;
BEGIN
  MAIN : PROCESS
    VARIABLE v : integer := -1000;
  BEGIN
    REPORT "R1: " & real'image(real(v * G));
    REPORT "R2: " & real'image(real(-100 * G));
    REPORT "R3: " & real'image(real(-1000));
    REPORT "R4: " & real'image(real(v));
    FOR i IN -100 TO -100 LOOP
      REPORT "R5: " & real'image(real(i));
    END LOOP;
    FOR i IN 101 TO 101 LOOP
      REPORT "R6: " & real'image(real(i * G));
    END LOOP;
    REPORT "REAL_NEG_CONV_DONE";
    WAIT;
  END PROCESS;
END ARCHITECTURE;
