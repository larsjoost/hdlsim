-- EXPECTED-RED fixture: concurrent/process stores of record values into
-- elements or subarrays of a composite signal must be readable back.
--
-- Rule (IEEE 1076-1993/2008 signal-assignment semantics): assigning a
-- record value to a single element of a two-level array signal (a signal
-- of an array-of-array-of-records type), to a whole subarray slice, or to
-- a whole record signal updates that signal's value; any later read of
-- the stored location — a field select, a record-equality comparison, or
-- a whole-element copy — returns the stored value.
--
-- Red rows (hdlsim):
--   R1  per-element store m(0)(i) <= a(i) inside a FOR-GENERATE (the
--       float_multistream_operator assign_first_stage shape), field
--       readback
--   R2  plain concurrent element store into a two-level signal
--   R3  process element store into a two-level signal
--   R4  whole-record store to a bare record signal, field readback (the
--       read returns raw memory bits, not the stored value)
--   R5  whole-subarray concurrent store into a two-level signal
--   R6  record-equality comparison of a stored two-level element
--   R7  whole-record variable copy of the stored record signal
--   R8  whole-subarray variable copy of the stored row
-- Control row:
--   R9  per-element store into a one-level array-of-records signal
--       (works today; kept adjacent so the fixer sees which store path
--       breaks)
--
-- Reference (Questa 2021.4, same file): all rows true, COMPOSITE_ELEM_STORE_DONE, 0 errors.
--
-- Census context: float_multistream_operator's assign_first_stage writes
-- stage_array_i(0)(i) <= a(i) into a two-level array-of-float_t signal;
-- under hdlsim those elements stay uninitialized, so the compare tree at
-- every downstream stage sees meta-valued float_t operands and
-- tb_float_multistream_max fails 247 "Float zero representation error"
-- checks, while the reference simulator runs the same testbench with
-- zero errors.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

PACKAGE composite_elem_store_pkg IS
  TYPE rec_t IS RECORD
    v : real;
  END RECORD;
  TYPE arr_t IS ARRAY (natural RANGE <>) OF rec_t;
  TYPE mat_t IS ARRAY (natural RANGE <>) OF arr_t;
  FUNCTION mk(x : real) RETURN rec_t;
END PACKAGE;

PACKAGE BODY composite_elem_store_pkg IS
  FUNCTION mk(x : real) RETURN rec_t IS
  BEGIN
    RETURN (v => x);
  END FUNCTION;
END PACKAGE BODY;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE work.composite_elem_store_pkg.ALL;

ENTITY composite_elem_store_probe IS
END ENTITY;

ARCHITECTURE sim OF composite_elem_store_probe IS
  SIGNAL m : mat_t(0 TO 2)(0 TO 1);
  SIGNAL a : arr_t(0 TO 1);
  SIGNAL one : rec_t;
  SIGNAL r1v0, r1v1, r2v, r3v, r4v, r5v, r9v0, r9v1 : real;
BEGIN

  -- stimulus: element stores into the one-level array (control shape)
  assign_a : FOR i IN 0 TO 1 GENERATE
    a(i) <= mk(10.0 + real(i));
  END GENERATE;

  -- R1: per-element store into the two-level signal, FOR-GENERATE
  assign_m0 : FOR i IN 0 TO 1 GENERATE
    m(0)(i) <= a(i);
  END GENERATE;

  -- R2: plain concurrent single element store
  m(1)(0) <= mk(99.0);

  -- R5: whole-subarray concurrent store
  m(2) <= (mk(55.0), mk(66.0));

  -- R3: process element store
  PROCESS (a)
  BEGIN
    m(1)(1) <= a(1);
  END PROCESS;

  -- R4: whole-record store to a bare record signal
  one <= mk(77.0);

  -- R9 control: one-level readback
  r9v0 <= a(0).v;
  r9v1 <= a(1).v;

  -- readbacks
  r1v0 <= m(0)(0).v;
  r1v1 <= m(0)(1).v;
  r2v  <= m(1)(0).v;
  r3v  <= m(1)(1).v;
  r4v  <= one.v;
  r5v  <= m(2)(1).v;

  CHECK : PROCESS
    VARIABLE ok1, ok2, ok3, ok4, ok5, ok6, ok7, ok8, ok9 : boolean;
    VARIABLE mr : rec_t;
    VARIABLE mr2 : rec_t;
    VARIABLE sub : arr_t(0 TO 1);
  BEGIN
    WAIT FOR 5 ns;
    ok1 := (r1v0 = 10.0 AND r1v1 = 11.0);
    ok2 := (r2v = 99.0);
    ok3 := (r3v = 11.0);
    ok4 := (r4v = 77.0);
    ok5 := (r5v = 66.0);
    -- R6: record equality on the stored two-level element
    mr := m(0)(1);
    ok6 := (mr = a(1));
    -- R7: whole-record copy of the stored record signal
    mr2 := one;
    ok7 := (mr2.v = 77.0);
    -- R8: whole-subarray copy of the stored row
    sub := m(0);
    ok8 := (sub(0) = a(0) AND sub(1) = a(1));
    ok9 := (r9v0 = 10.0 AND r9v1 = 11.0);
    REPORT "R1: " & boolean'image(ok1);
    REPORT "R2: " & boolean'image(ok2);
    REPORT "R3: " & boolean'image(ok3);
    REPORT "R4: " & boolean'image(ok4);
    REPORT "R5: " & boolean'image(ok5);
    REPORT "R6: " & boolean'image(ok6);
    REPORT "R7: " & boolean'image(ok7);
    REPORT "R8: " & boolean'image(ok8);
    REPORT "R9: " & boolean'image(ok9);
    IF (ok1 AND ok2 AND ok3 AND ok4 AND ok5 AND ok6 AND ok7 AND ok8 AND ok9) THEN
      REPORT "COMPOSITE_ELEM_STORE_DONE";
    ELSE
      REPORT "COMPOSITE_ELEM_STORE_FAILED" SEVERITY error;
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;
