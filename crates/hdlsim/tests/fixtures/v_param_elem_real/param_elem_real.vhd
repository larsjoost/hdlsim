-- EXPECTED-RED fixture: an array-of-real subprogram formal must deliver
-- its elements on element reads.
--
-- Rule (IEEE 1076-1993/2008 subprogram parameter semantics): when a
-- signal is passed as a subprogram actual, the formal is a view of the
-- actual's value; an element read of the formal (directly or after a
-- whole-array copy into a local variable) returns the corresponding
-- element of the actual's current value. In particular the read never
-- returns raw memory contents.
--
-- Red rows (hdlsim): with a real-array SIGNAL actual that has been
-- updated after initialization, an array-of-real formal's element reads
-- inside the subprogram return undereferenced memory (pointer-sized
-- garbage, e.g. 4.2e19) instead of the actual's element values:
--   R1  formal element read inside an expression, summed over f'range
--   R2  whole-array copy of the formal into a local variable, then
--       element reads (the copy propagates the same garbage)
-- Control rows:
--   R3  direct element read of the signal in an expression (no
--       subprogram) — works today
--   R4  the same in a process context — works today
--   R5  constant (aggregate literal) actual to the same function —
--       works today
--   R6  integer-array formal with a signal actual — works today
--
-- Reference (Questa 2021.4, same fixture): all rows pass,
-- PARAM_ELEM_REAL_DONE, 0 errors.
--
-- Census context: tb_float_taylor_series computes its expected value with
-- `expected_q_i <= get_taylor_series(x, f)` where f is a real-array
-- signal; after the first stimulus update hdlsim evaluates the function
-- over undereferenced memory (expected 5.7e20 where the true value is
-- -320), so all 21 data checks report against a corrupted expected while
-- the DUT's own output is correct. The same corruption surfaced as
-- per-iteration garbage terms in the sccore math package's
-- get_taylor_series (f(i) * (x_a ** i) / real(factorial(i)) with correct
-- operands evaluated separately).

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

PACKAGE param_elem_real_pkg IS
  TYPE ra_t IS ARRAY (natural RANGE <>) OF real;
  TYPE int_array_t IS ARRAY (natural RANGE <>) OF integer;
  FUNCTION sum_scaled(f : ra_t) RETURN real;
  FUNCTION sum_scaled_copy(f : ra_t) RETURN real;
  FUNCTION sum_int(f : int_array_t) RETURN integer;
END PACKAGE;

PACKAGE BODY param_elem_real_pkg IS
  FUNCTION sum_scaled(f : ra_t) RETURN real IS
    VARIABLE result_v : real := 0.0;
  BEGIN
    FOR i IN f'range LOOP
      result_v := result_v + f(i) * 1.0;
    END LOOP;
    RETURN result_v;
  END FUNCTION;

  FUNCTION sum_scaled_copy(f : ra_t) RETURN real IS
    VARIABLE result_v : real := 0.0;
    VARIABLE floc : ra_t(0 TO 2);
  BEGIN
    floc := f;
    FOR i IN floc'range LOOP
      result_v := result_v + floc(i) * 1.0;
    END LOOP;
    RETURN result_v;
  END FUNCTION;

  FUNCTION sum_int(f : int_array_t) RETURN integer IS
    VARIABLE result_v : integer := 0;
  BEGIN
    FOR i IN f'range LOOP
      result_v := result_v + f(i) * 1;
    END LOOP;
    RETURN result_v;
  END FUNCTION;
END PACKAGE BODY;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE work.param_elem_real_pkg.ALL;

ENTITY param_elem_real_probe IS
END ENTITY;

ARCHITECTURE sim OF param_elem_real_probe IS
  SIGNAL f  : ra_t(0 TO 2) := (OTHERS => 0.0);
  SIGNAL fi : int_array_t(0 TO 2);
  SIGNAL q1, q2, q3, q4, q5 : real;
  SIGNAL q6 : integer;
BEGIN

  -- R1: formal element reads in an expression, signal actual
  q1 <= sum_scaled(f);

  -- R2: copy-then-read, signal actual
  q2 <= sum_scaled_copy(f);

  -- R3: direct signal element read in an expression (control)
  q3 <= f(0) * 1.0;

  -- R4: the same in a process (control)
  PROCESS (f)
  BEGIN
    q4 <= f(0) * 1.0;
  END PROCESS;

  -- R5: constant actual (control)
  q5 <= sum_scaled((-10.0, -9.0, -8.0));

  -- R6: integer-array formal, signal actual (control)
  q6 <= sum_int(fi);

  CHECK : PROCESS
  BEGIN
    f  <= (-10.0, -9.0, -8.0);
    fi <= (10, 9, 8);
    WAIT FOR 5 ns;
    REPORT "R1: " & real'image(q1);
    REPORT "R2: " & real'image(q2);
    REPORT "R3: " & real'image(q3);
    REPORT "R4: " & real'image(q4);
    REPORT "R5: " & real'image(q5);
    REPORT "R6: " & integer'image(q6);
    IF (q1 = -27.0 AND q2 = -27.0 AND q3 = -10.0 AND q4 = -10.0 AND
        q5 = -27.0 AND q6 = 27) THEN
      REPORT "PARAM_ELEM_REAL_DONE";
    ELSE
      REPORT "PARAM_ELEM_REAL_FAILED" SEVERITY error;
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;
