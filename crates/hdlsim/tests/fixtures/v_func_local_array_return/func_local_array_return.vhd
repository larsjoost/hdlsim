-- A subprogram-local array variable must map indexes per its declared
-- range, and RETURN must copy it exactly
-- (invented names, fresh from IEEE 1076-1993/2008 subprogram semantics).
--
-- Rule: a variable of an unconstrained array type declared inside a
-- function -- whether its range comes from the parameter's range
-- attribute or an explicit discrete range -- is an ordinary array
-- variable: result_v(i) addresses element i per the declared direction,
-- 'left/'right/'low/'high follow the declaration, and RETURN copies the
-- value so the caller's result equals the local, element for element.
--
-- Expected (Questa 2021.4, all rows): R1=true R2=true R3=true R4=true
-- R5=true R6=true R7=true R8=true R9=true FUNC_LOCAL_ARRAY_DONE.
--
-- hdlsim currently returns a function-local array variable with its
-- element order REVERSED, and resolves a parameter's 'range attribute
-- used as the local's subtype indication to a BIT range instead of the
-- element range: with arg a 3-element array of 64-bit reals,
-- VARIABLE v : arr_t(arg'range) has bounds 191 downto 0 (evidence row
-- R5) instead of the parameter's 0 to 2, internal reads (R3, R4) and the
-- returned array (R1, R2) are element-reversed, and the reversed result
-- propagates into a signal assigned from the function call (R9). The
-- reversed direction survives every declaration style: explicit 0 to 2
-- local with a literal loop range (R1), whole-variable assign (R2), a
-- downto-directed parameter (R6), and an array-of-records element type
-- (R7). Controls: a process-local array variable in both directions
-- (R8) already maps indexes correctly.
--
-- Census context: the sccore math package's conv_float_array
-- (VARIABLE result_v : float_array_t(arg'range); element-wise
-- conv_float loop; RETURN result_v) feeds every array-of-float port in
-- the taylor/sin/cos/to-polar/tone-generator testbench family; under
-- hdlsim the converted array arrives element-reversed and those
-- testbenches fail with zero-valued outputs (tb_float_taylor_series 21,
-- tb_float_cos 203, tb_float_sin_bundle 674, tb_complex_float_to_polar
-- 374 checks), while the reference simulator passes each testbench with
-- zero errors.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.math_real.ALL;

PACKAGE func_local_pkg IS
  TYPE ra_t IS ARRAY (natural RANGE <>) OF real;
  TYPE item_t IS RECORD
    v : real;
  END RECORD;
  TYPE item_array_t IS ARRAY (natural RANGE <>) OF item_t;

  -- element-wise copy through an explicitly ranged local
  FUNCTION f_explicit_copy(arg : ra_t) RETURN ra_t;
  -- whole-variable copy through a parameter-ranged local
  FUNCTION f_whole_copy(arg : ra_t) RETURN ra_t;
  -- element-wise copy through a parameter-ranged local
  FUNCTION f_range_copy(arg : ra_t) RETURN ra_t;
  -- what did the loop write to the lowest slot?
  FUNCTION f_low_read(arg : ra_t) RETURN real;
  -- the local's resolved 'left bound (0 expected)
  FUNCTION f_left(arg : ra_t) RETURN integer;
  -- downto-directed parameter variant
  FUNCTION f_downto_copy(arg : ra_t) RETURN ra_t;
  -- record-element variant
  FUNCTION f_item_copy(arg : item_array_t) RETURN item_array_t;
END PACKAGE;

PACKAGE BODY func_local_pkg IS
  FUNCTION f_explicit_copy(arg : ra_t) RETURN ra_t IS
    VARIABLE result_v : ra_t(0 TO 2);
  BEGIN
    FOR i IN 0 TO 2 LOOP
      result_v(i) := arg(i);
    END LOOP;
    RETURN result_v;
  END FUNCTION;

  FUNCTION f_whole_copy(arg : ra_t) RETURN ra_t IS
    VARIABLE result_v : ra_t(arg'range);
  BEGIN
    result_v := arg;
    RETURN result_v;
  END FUNCTION;

  FUNCTION f_range_copy(arg : ra_t) RETURN ra_t IS
    VARIABLE result_v : ra_t(arg'range);
  BEGIN
    FOR i IN arg'range LOOP
      result_v(i) := arg(i);
    END LOOP;
    RETURN result_v;
  END FUNCTION;

  FUNCTION f_low_read(arg : ra_t) RETURN real IS
    VARIABLE result_v : ra_t(0 TO 2);
  BEGIN
    FOR i IN 0 TO 2 LOOP
      result_v(i) := arg(i);
    END LOOP;
    RETURN result_v(result_v'low);
  END FUNCTION;

  FUNCTION f_left(arg : ra_t) RETURN integer IS
    VARIABLE result_v : ra_t(arg'range);
  BEGIN
    RETURN result_v'left;
  END FUNCTION;

  FUNCTION f_downto_copy(arg : ra_t) RETURN ra_t IS
    VARIABLE result_v : ra_t(arg'range);
  BEGIN
    FOR i IN arg'range LOOP
      result_v(i) := arg(i);
    END LOOP;
    RETURN result_v;
  END FUNCTION;

  FUNCTION f_item_copy(arg : item_array_t) RETURN item_array_t IS
    VARIABLE result_v : item_array_t(arg'range);
  BEGIN
    FOR i IN arg'range LOOP
      result_v(i) := arg(i);
    END LOOP;
    RETURN result_v;
  END FUNCTION;
END PACKAGE BODY;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.math_real.ALL;
USE work.func_local_pkg.ALL;

ENTITY func_local_array_return_probe IS
END ENTITY;

ARCHITECTURE sim OF func_local_array_return_probe IS
  SIGNAL f  : ra_t(0 TO 2) := (0.0, 0.0, 0.0);
  SIGNAL fd : ra_t(2 DOWNTO 0);
  SIGNAL fi : item_array_t(0 TO 2);
  SIGNAL s1, s2, s3, s6 : ra_t(0 TO 2);
  SIGNAL s7 : real;
  SIGNAL s9 : ra_t(0 TO 2);
  SIGNAL r4 : real;
  SIGNAL r5 : integer;
BEGIN

  STIM : PROCESS
  BEGIN
    WAIT FOR 1 ns;
    f  <= (10.0, 20.0, 30.0);
    fd <= (30.0, 20.0, 10.0);
    fi <= ((v => 10.0), (v => 20.0), (v => 30.0));
    WAIT;
  END PROCESS;

  s1 <= f_explicit_copy(f);
  s2 <= f_whole_copy(f);
  s3 <= f_range_copy(f);
  r4 <= f_low_read(f);
  r5 <= f_left(f);
  s6 <= f_downto_copy(fd);
  s7 <= f_item_copy(fi)(1).v;
  s9 <= f_range_copy(f);

  CHECK : PROCESS
    VARIABLE ok1, ok2, ok3, ok6, ok7, ok9 : boolean;
    VARIABLE pv : ra_t(0 TO 2);
    VARIABLE pw : ra_t(2 DOWNTO 0);
    VARIABLE ok8 : boolean;
  BEGIN
    WAIT FOR 5 ns;
    -- R8 control: process-local arrays in both directions
    pv(0) := 10.0; pv(1) := 20.0; pv(2) := 30.0;
    pw(0) := 10.0; pw(1) := 20.0; pw(2) := 30.0;
    ok8 := (pv(0) = 10.0 AND pv(2) = 30.0 AND pw(0) = 10.0 AND pw(2) = 30.0);
    ok1 := (s1(0) = 10.0 AND s1(1) = 20.0 AND s1(2) = 30.0);
    ok2 := (s2(0) = 10.0 AND s2(1) = 20.0 AND s2(2) = 30.0);
    ok3 := (s3(0) = 10.0 AND s3(1) = 20.0 AND s3(2) = 30.0);
    ok6 := (s6(0) = 30.0 AND s6(1) = 20.0 AND s6(2) = 10.0);
    ok7 := (s7 = 20.0);
    ok9 := (s9(0) = 10.0);
    REPORT "R1: " & boolean'image(ok1);
    REPORT "R2: " & boolean'image(ok2);
    REPORT "R3: " & boolean'image(ok3);
    REPORT "R4: " & boolean'image(r4 = 10.0);
    REPORT "R5: " & boolean'image(r5 = 0);
    REPORT "R6: " & boolean'image(ok6);
    REPORT "R7: " & boolean'image(ok7);
    REPORT "R8: " & boolean'image(ok8);
    REPORT "R9: " & boolean'image(ok9);
    IF (ok1 AND ok2 AND ok3 AND r4 = 10.0 AND r5 = 0 AND ok6 AND ok7 AND ok8 AND ok9) THEN
      REPORT "FUNC_LOCAL_ARRAY_DONE";
    ELSE
      REPORT "FUNC_LOCAL_ARRAY_FAILED" SEVERITY error;
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;
