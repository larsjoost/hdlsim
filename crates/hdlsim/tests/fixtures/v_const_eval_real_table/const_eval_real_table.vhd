-- Constant-evaluated functions must evaluate user math tables correctly
-- (invented names, fresh from IEEE 1076-1993/2008 elaboration rules).
--
-- Rule: a signal or constant initializer is an elaboration-time expression;
-- a function called there must evaluate exactly as it does at runtime.
-- A function-local CONSTANT array of REAL elements is an ordinary local
-- constant: reading C_LN_TAB(j) inside the function must return the j-th
-- table element (as direct indexing of a package-level constant and as the
-- runtime call already do), and the function result must be the table's
-- mathematical value.
--
-- Expected (Questa 2021.4, all rows): R1=true R2=true R3=true R4=true
-- R5=true R6=true CONST_EVAL_REAL_TABLE_DONE.
--
-- hdlsim currently mis-evaluates the constant-evaluated call chain when a
-- function-local REAL-element table participates: the array signal
-- initializer (R1) yields X fields for the initialized elements (and with
-- the design's own table shape, an unnormalized IEEE-decomposed encoding
-- instead), the downstream reciprocal assembly propagates the X entry (R3),
-- and the entry's REAL value field does not participate in arithmetic (R7).
-- Controls: a record CONSTANT through the same conv chain (R2), the same
-- calls at runtime (R4, R5) and a function-local INTEGER table (R6)
-- evaluate correctly.
--
-- Census context: a floating-point unit's reciprocal lookup table
-- (`SIGNAL memory_i : memory_t := populate_memory`) is populated at
-- elaboration by a conv chain whose normalization uses a user math_real
-- package's LOG2/FLOOR, themselves backed by function-local REAL tables
-- (the IEEE 1076.2 reference implementation style). With the table reads
-- mis-evaluated every LUT entry encodes with a broken exponent/mantissa
-- and the reciprocal returns ~2/3 of the expected value (the checker
-- reports 3.0/3.0 = 2.499969, a constant +149.99% error) while the
-- reference simulator passes the same testbench with zero errors.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

PACKAGE mathr_pkg IS
  CONSTANT C_LOG2_OF_E : real := 1.4426950408889634;
  CONSTANT C_LN_OF_2   : real := 0.6931471805599453;

  FUNCTION ln (
    arg : real)
    RETURN real;

  FUNCTION log2 (
    arg : real)
    RETURN real;

  FUNCTION floor (
    arg : real)
    RETURN real;

  FUNCTION pow2 (
    arg : integer)
    RETURN real;

  FUNCTION lookup3 (
    arg : integer)
    RETURN integer;
END PACKAGE;

PACKAGE BODY mathr_pkg IS

  -- Natural log with a function-local REAL table (values are my own:
  -- ln(1 + j/16) for j = 0..16, linear+series correction after lookup).
  FUNCTION ln (
    arg : real)
    RETURN real IS
    TYPE ln_tab_t IS ARRAY (natural range <>) OF real;
    CONSTANT C_LN_TAB : ln_tab_t(0 TO 16) := (
      0.0, 0.06062462181643484, 0.11778303565638346, 0.17185025692665923,
      0.22314355131420976, 0.27193371548364176, 0.3184537311185346,
      0.3629054936893685, 0.4054651081081644, 0.44628710262841953,
      0.4855078157817008, 0.5232481437645479, 0.5596157879354227,
      0.5947071077466928, 0.6286086594223741, 0.661398482245365,
      0.6931471805599453);
    VARIABLE v_v : real;
    VARIABLE e_v : integer := 0;
    VARIABLE j_v : integer;
    VARIABLE f_v : real;
  BEGIN
    IF arg <= 0.0 THEN
      RETURN -1.0E308;
    END IF;
    IF arg = 1.0 THEN
      RETURN 0.0;
    END IF;
    v_v := arg;
    WHILE v_v >= 2.0 LOOP
      v_v := v_v / 2.0;
      e_v := e_v + 1;
    END LOOP;
    WHILE v_v < 1.0 LOOP
      v_v := v_v * 2.0;
      e_v := e_v - 1;
    END LOOP;
    j_v := integer((v_v - 1.0) * 16.0);
    IF j_v > 16 THEN
      j_v := 16;
    END IF;
    f_v := v_v - 1.0 - real(j_v) / 16.0;
    RETURN C_LN_TAB(j_v) + f_v - f_v * f_v / 2.0 + f_v * f_v * f_v / 3.0
           + real(e_v) * C_LN_OF_2;
  END FUNCTION ln;

  FUNCTION log2 (
    arg : real)
    RETURN real IS
  BEGIN
    RETURN ln(arg) * C_LOG2_OF_E;
  END FUNCTION log2;

  FUNCTION floor (
    arg : real)
    RETURN real IS
    VARIABLE i_v : integer;
  BEGIN
    i_v := integer(arg);
    IF real(i_v) > arg THEN
      i_v := i_v - 1;
    END IF;
    RETURN real(i_v);
  END FUNCTION floor;

  FUNCTION pow2 (
    arg : integer)
    RETURN real IS
    VARIABLE v_v : real := 1.0;
    VARIABLE n_v : integer := arg;
  BEGIN
    WHILE n_v > 0 LOOP
      v_v := v_v * 2.0;
      n_v := n_v - 1;
    END LOOP;
    WHILE n_v < 0 LOOP
      v_v := v_v / 2.0;
      n_v := n_v + 1;
    END LOOP;
    RETURN v_v;
  END FUNCTION pow2;

  -- Control: a function-local INTEGER table (cubes) — the same shape with
  -- non-real elements.
  FUNCTION lookup3 (
    arg : integer)
    RETURN integer IS
    TYPE cube_tab_t IS ARRAY (natural range <>) OF integer;
    CONSTANT C_CUBE_TAB : cube_tab_t(0 TO 4) := (0, 1, 8, 27, 64);
  BEGIN
    IF arg < 0 OR arg > 4 THEN
      RETURN 0;
    END IF;
    RETURN C_CUBE_TAB(arg);
  END FUNCTION lookup3;

END PACKAGE BODY;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;
USE work.mathr_pkg.ALL;

PACKAGE item_pkg IS
  CONSTANT C_MANTISSA_WIDTH : positive := 24;
  CONSTANT C_EXPONENT_WIDTH : positive := 8;
  CONSTANT C_BIAS           : integer := 127;

  SUBTYPE mantissa_t IS unsigned(0 TO C_MANTISSA_WIDTH - 1);
  SUBTYPE exponent_t IS unsigned(0 TO C_EXPONENT_WIDTH - 1);

  TYPE item_t IS RECORD
    v        : real;
    sign     : std_ulogic;
    mantissa : mantissa_t;
    exponent : exponent_t;
  END RECORD;

  -- Normalized [1,2) encoding: mantissa = frac * 2**23 (24 bits including
  -- the implicit-1 MSB), exponent = floor(log2(arg)) + 127.
  FUNCTION conv_float (
    arg                            : real;
    CONSTANT C_MANTISSA_DATA_WIDTH : integer RANGE 1 TO C_MANTISSA_WIDTH :=
    C_MANTISSA_WIDTH)
    RETURN item_t;

  FUNCTION conv_float (
    arg : integer)
    RETURN item_t;

  FUNCTION is_zero (
    arg : item_t)
    RETURN boolean;

  FUNCTION "/" (
    l          : item_t;
    CONSTANT r : integer)
    RETURN item_t;

  FUNCTION conv_real (
    arg : item_t)
    RETURN real;
END PACKAGE;

PACKAGE BODY item_pkg IS

  FUNCTION conv_float (
    arg                            : real;
    CONSTANT C_MANTISSA_DATA_WIDTH : integer RANGE 1 TO C_MANTISSA_WIDTH :=
    C_MANTISSA_WIDTH)
    RETURN item_t IS
    VARIABLE e_v      : integer;
    VARIABLE frac_v   : real;
    VARIABLE result_v : item_t;
  BEGIN
    IF arg = 0.0 THEN
      result_v.v := 0.0;
      result_v.sign := '0';
      result_v.mantissa := (OTHERS => '0');
      result_v.exponent := conv_unsigned(0, C_EXPONENT_WIDTH);
      RETURN result_v;
    END IF;
    IF arg < 0.0 THEN
      result_v.sign := '1';
    ELSE
      result_v.sign := '0';
    END IF;
    frac_v := ABS(arg);
    e_v := integer(floor(log2(frac_v)));
    frac_v := frac_v / pow2(e_v);
    result_v.v := arg;
    result_v.mantissa := (OTHERS => '0');
    result_v.mantissa(0 TO C_MANTISSA_DATA_WIDTH - 1) :=
      conv_unsigned(integer(frac_v * pow2(C_MANTISSA_DATA_WIDTH - 1)),
                    C_MANTISSA_DATA_WIDTH);
    result_v.exponent := conv_unsigned(e_v + C_BIAS, C_EXPONENT_WIDTH);
    result_v.v := conv_real(result_v);
    RETURN result_v;
  END FUNCTION conv_float;

  FUNCTION conv_float (
    arg : integer)
    RETURN item_t IS
  BEGIN
    RETURN conv_float(real(arg));
  END FUNCTION conv_float;

  FUNCTION is_zero (
    arg : item_t)
    RETURN boolean IS
    VARIABLE result_v : boolean := false;
  BEGIN
    IF (arg.mantissa = 0 AND arg.exponent = 0) THEN
      result_v := true;
    END IF;
    RETURN result_v;
  END FUNCTION is_zero;

  FUNCTION "/" (
    l          : item_t;
    CONSTANT r : integer)
    RETURN item_t IS
    VARIABLE result_v : item_t := l;
  BEGIN
    IF (NOT is_zero(l)) THEN
      result_v.exponent :=
        result_v.exponent - conv_unsigned(integer(log2(real(r))), exponent_t'length);
    END IF;
    result_v.v := conv_real(result_v);
    RETURN result_v;
  END "/";

  FUNCTION conv_real (
    arg : item_t)
    RETURN real IS
    VARIABLE result_v : real;
  BEGIN
    result_v := (real(conv_integer(arg.mantissa)) / pow2(C_MANTISSA_WIDTH))
                * pow2(conv_integer(arg.exponent) - 126);
    IF arg.sign = '1' THEN
      result_v := -result_v;
    END IF;
    RETURN result_v;
  END FUNCTION conv_real;

END PACKAGE BODY;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;
USE work.item_pkg.ALL;
USE work.mathr_pkg.ALL;

ENTITY const_eval_real_table IS
END ENTITY const_eval_real_table;

ARCHITECTURE sim OF const_eval_real_table IS

  CONSTANT C_IN_WIDTH : integer := 10;
  CONSTANT C_SIZE     : integer := 2 ** C_IN_WIDTH;

  TYPE memory_t IS ARRAY (0 TO C_SIZE - 1) OF item_t;

  -- Seed entry: 1.0 with the low table bits overwritten by the index —
  -- entry i encodes 1 + i/1024 (mantissa(1 TO 10) = i).
  FUNCTION get_item (
    arg : integer)
    RETURN item_t IS
    VARIABLE tmp_v : item_t;
  BEGIN
    tmp_v := conv_float(1.0);
    tmp_v.exponent := conv_unsigned(C_BIAS, exponent_t'length);
    tmp_v.mantissa(1 TO C_IN_WIDTH) := conv_unsigned(arg, C_IN_WIDTH);
    RETURN tmp_v;
  END FUNCTION get_item;

  -- Reciprocal LUT: entry i = 1 / (1 + i/1024), built at elaboration —
  -- entry 512 = 1/1.5 = 0.6666667 (exp 126, mantissa 0xAAAAAB).
  FUNCTION populate_memory
    RETURN memory_t IS
    VARIABLE result_v : memory_t;
  BEGIN
    FOR i IN 0 TO C_SIZE - 1 LOOP
      result_v(i) := conv_float(1.0 / conv_real(get_item(i)));
    END LOOP;
    RETURN result_v;
  END populate_memory;

  SIGNAL memory_i : memory_t := populate_memory;

  -- Constant-initialized record through the same conv chain.
  CONSTANT C_ENTRY : item_t := conv_float(0.6666666666666667);

  -- Control: a constant from the integer-table function.
  CONSTANT C_CUBE : integer := lookup3(3);

  SIGNAL a_s   : item_t;
  SIGNAL idx_i : integer;
  SIGNAL q_s   : item_t;

  FUNCTION get_index (
    arg : item_t)
    RETURN integer IS
  BEGIN
    RETURN conv_integer(unsigned(arg.mantissa(1 TO C_IN_WIDTH)));
  END FUNCTION get_index;

BEGIN

  a_s <= conv_float(3.0);
  idx_i <= get_index(a_s);

  -- The reciprocal q assembly (as the design's pipeline computes it):
  -- q = a with the mantissa replaced by '1' & LUT data and the exponent
  -- recombined; for a = 3.0 this yields 1/3.
  asm : PROCESS
    VARIABLE q_v : item_t;
  BEGIN
    WAIT FOR 1 ns;
    q_v := a_s;
    q_v.mantissa := (OTHERS => '0');
    q_v.mantissa(0 TO 16) := unsigned('1' & memory_i(idx_i).mantissa(1 TO 16));
    q_v.exponent := memory_i(idx_i).exponent - a_s.exponent
                    + conv_unsigned(C_BIAS, exponent_t'length);
    q_v.v := conv_real(q_v);
    q_s <= q_v;
    WAIT;
  END PROCESS;

  main : PROCESS
    VARIABLE rt_v : item_t;
    VARIABLE ok_v : boolean;
  BEGIN
    WAIT FOR 2 ns;

    -- R1: the elaboration-time LUT entry (the census shape).
    ok_v := conv_integer(memory_i(512).exponent) = 126
            AND conv_integer(memory_i(512).mantissa) = 11184811;
    IF ok_v THEN
      REPORT "R1=true" SEVERITY note;
    ELSE
      REPORT "R1=false exp=" & integer'image(conv_integer(memory_i(512).exponent)) &
        " (want 126) mnt=" & integer'image(conv_integer(memory_i(512).mantissa)) &
        " (want 11184811) val=" & real'image(memory_i(512).v) SEVERITY note;
    END IF;

    -- R2: the constant-initialized record.
    ok_v := conv_integer(C_ENTRY.exponent) = 126
            AND conv_integer(C_ENTRY.mantissa) = 11184811
            AND ABS(C_ENTRY.v - 0.6666666666666667) < 1.0E-4;
    IF ok_v THEN
      REPORT "R2=true" SEVERITY note;
    ELSE
      REPORT "R2=false exp=" & integer'image(conv_integer(C_ENTRY.exponent)) &
        " (want 126) mnt=" & integer'image(conv_integer(C_ENTRY.mantissa)) &
        " (want 11184811) val=" & real'image(C_ENTRY.v) SEVERITY note;
    END IF;

    -- R3: the end-to-end reciprocal assembly (q = 1/3 for a = 3.0).
    ok_v := ABS(conv_real(q_s) - 0.3333333333333333) < 1.0E-4;
    IF ok_v THEN
      REPORT "R3=true" SEVERITY note;
    ELSE
      REPORT "R3=false q=" & real'image(conv_real(q_s)) &
        " (want 0.3333333)" SEVERITY note;
    END IF;

    -- R4: control — the same conv chain at runtime.
    rt_v := conv_float(0.6666666666666667);
    ok_v := conv_integer(rt_v.exponent) = 126
            AND conv_integer(rt_v.mantissa) = 11184811;
    IF ok_v THEN
      REPORT "R4=true" SEVERITY note;
    ELSE
      REPORT "R4=false exp=" & integer'image(conv_integer(rt_v.exponent)) &
        " mnt=" & integer'image(conv_integer(rt_v.mantissa)) SEVERITY note;
    END IF;

    -- R5: control — runtime read of the real table through ln.
    ok_v := ABS(ln(2.0) - 0.6931471805599453) < 1.0E-6;
    IF ok_v THEN
      REPORT "R5=true" SEVERITY note;
    ELSE
      REPORT "R5=false ln(2)=" & real'image(ln(2.0)) &
        " (want 0.693147180559945)" SEVERITY note;
    END IF;

    -- R6: control — a function-local INTEGER table at elaboration.
    IF C_CUBE = 27 THEN
      REPORT "R6=true" SEVERITY note;
    ELSE
      REPORT "R6=false cube=" & integer'image(C_CUBE) &
        " (want 27)" SEVERITY note;
    END IF;

    -- R7: the LUT entry's value field in arithmetic (not just a report).
    ok_v := ABS(memory_i(512).v - 0.6666666666666667) < 1.0E-4;
    IF ok_v THEN
      REPORT "R7=true" SEVERITY note;
    ELSE
      REPORT "R7=false val=" & real'image(memory_i(512).v) &
        " diff=" & real'image(ABS(memory_i(512).v - 0.6666666666666667)) SEVERITY note;
    END IF;

    REPORT "CONST_EVAL_REAL_TABLE_DONE" SEVERITY note;
    WAIT;
  END PROCESS;

END ARCHITECTURE;
