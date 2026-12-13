-- EXPECTED-RED fixture: loop control statements (EXIT / NEXT) inside a
-- subprogram (function) body must take effect.
--
-- Rule (VHDL LRM): an EXIT statement inside a loop exits the innermost
-- enclosing loop (or the labelled one); a NEXT starts the next iteration.
-- This must hold wherever the loop appears — in a process body or in a
-- subprogram body alike.
--
-- Reference (Questa 2021.4, vcom -2008, vsim -c work.subprogram_loop_exit_probe
-- -voptargs=+acc): all rows R1..R10 true.
--
-- Current wrong output (hdlsim): EXIT and NEXT inside a FUNCTION's loop are
-- ignored — the loop always runs to normal completion. R1..R6 false
-- (R1/R2: 14 instead of 1; R3: 14 instead of 6; R4: 14 instead of 1;
-- R5: 14 instead of 13; R6: 196 instead of 1; R10: 17 instead of 20).
-- Controls R7..R9 (RETURN inside a loop; EXIT inside a process loop) are
-- already correct under hdlsim.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY subprogram_loop_exit_probe IS
END ENTITY;

ARCHITECTURE sim OF subprogram_loop_exit_probe IS
  TYPE slv_t IS ARRAY (natural RANGE <>) OF std_ulogic;

  FUNCTION f_downto_bare_exit RETURN integer IS
    VARIABLE c : integer := 0;
  BEGIN
    FOR i IN 30 DOWNTO 17 LOOP
      c := c + 1;
      EXIT;
    END LOOP;
    RETURN c;
  END FUNCTION;

  FUNCTION f_to_bare_exit RETURN integer IS
    VARIABLE c : integer := 0;
  BEGIN
    FOR i IN 17 TO 30 LOOP
      c := c + 1;
      EXIT;
    END LOOP;
    RETURN c;
  END FUNCTION;

  FUNCTION f_downto_exit_in_if RETURN integer IS
    VARIABLE c : integer := 0;
  BEGIN
    FOR i IN 30 DOWNTO 17 LOOP
      c := c + 1;
      IF i = 25 THEN
        EXIT;
      END IF;
    END LOOP;
    RETURN c;
  END FUNCTION;

  FUNCTION f_while_exit_in_if RETURN integer IS
    VARIABLE c : integer := 0;
    VARIABLE i : integer := 30;
  BEGIN
    WHILE i >= 17 LOOP
      c := c + 1;
      IF i = 30 THEN
        EXIT;
      END IF;
      i := i - 1;
    END LOOP;
    RETURN c;
  END FUNCTION;

  FUNCTION f_next_in_if RETURN integer IS
    VARIABLE c : integer := 0;
  BEGIN
    FOR i IN 17 TO 30 LOOP
      IF i = 17 THEN
        NEXT;
      END IF;
      c := c + 1;
    END LOOP;
    RETURN c;
  END FUNCTION;

  FUNCTION f_nested_exit RETURN integer IS
    VARIABLE c : integer := 0;
  BEGIN
    FOR i IN 17 TO 30 LOOP
      FOR j IN 17 TO 30 LOOP
        c := c + 1;
        EXIT;
      END LOOP;
      EXIT;
    END LOOP;
    RETURN c;
  END FUNCTION;

  FUNCTION f_return_in_loop RETURN integer IS
  BEGIN
    FOR i IN 17 TO 30 LOOP
      IF i = 20 THEN
        RETURN i;
      END IF;
    END LOOP;
    RETURN -1;
  END FUNCTION;

  -- The design shape that exposed the defect: scan a vector from the top for
  -- the first bit differing from the sign bit, return its index, EXIT.
  FUNCTION f_first_non_sign RETURN integer IS
    VARIABLE w      : std_ulogic_vector(31 DOWNTO 0);
    VARIABLE sign   : std_ulogic;
    VARIABLE result : integer := -1;
  BEGIN
    w    := (OTHERS => '0');
    w(20) := '1';
    w(17) := '1';
    sign := w(31);
    FOR i IN 30 DOWNTO 17 LOOP
      IF w(i) /= sign THEN
        result := i;
        EXIT;
      END IF;
    END LOOP;
    RETURN result;
  END FUNCTION;
BEGIN
  PROCESS
    VARIABLE r1  : integer;
    VARIABLE r2  : integer;
    VARIABLE r3  : integer;
    VARIABLE r4  : integer;
    VARIABLE r5  : integer;
    VARIABLE r6  : integer;
    VARIABLE r7  : integer;
    VARIABLE r8  : integer;
    VARIABLE r9  : integer;
    VARIABLE r10 : integer;
    VARIABLE ok  : boolean;
  BEGIN
    r1  := f_downto_bare_exit;
    r2  := f_to_bare_exit;
    r3  := f_downto_exit_in_if;
    r4  := f_while_exit_in_if;
    r5  := f_next_in_if;
    r6  := f_nested_exit;
    r7  := f_return_in_loop;
    r10 := f_first_non_sign;

    -- controls: the same loop-control shapes inside a PROCESS work already
    ok := false;
    FOR i IN 30 DOWNTO 17 LOOP
      ok := true;
      EXIT;
    END LOOP;
    IF ok THEN
      r8 := 1;
    ELSE
      r8 := 0;
    END IF;

    ok := false;
    FOR i IN 17 TO 30 LOOP
      ok := true;
      EXIT;
    END LOOP;
    IF ok THEN
      r9 := 1;
    ELSE
      r9 := 0;
    END IF;

    REPORT "R1 fn-for-downto-bare-exit want 1 got " & integer'image(r1);
    REPORT "R2 fn-for-to-bare-exit want 1 got " & integer'image(r2);
    REPORT "R3 fn-for-downto-exit-in-if want 6 got " & integer'image(r3);
    REPORT "R4 fn-while-exit-in-if want 1 got " & integer'image(r4);
    REPORT "R5 fn-for-next-in-if want 13 got " & integer'image(r5);
    REPORT "R6 fn-nested-exit want 1 got " & integer'image(r6);
    REPORT "R7 fn-return-in-loop want 20 got " & integer'image(r7);
    REPORT "R8 proc-downto-exit-in-if want 1 got " & integer'image(r8);
    REPORT "R9 proc-to-exit-in-if want 1 got " & integer'image(r9);
    REPORT "R10 fn-first-non-sign want 20 got " & integer'image(r10);

    IF r1 = 1 THEN
      REPORT "R1: true";
    ELSE
      REPORT "R1: false";
    END IF;
    IF r2 = 1 THEN
      REPORT "R2: true";
    ELSE
      REPORT "R2: false";
    END IF;
    IF r3 = 6 THEN
      REPORT "R3: true";
    ELSE
      REPORT "R3: false";
    END IF;
    IF r4 = 1 THEN
      REPORT "R4: true";
    ELSE
      REPORT "R4: false";
    END IF;
    IF r5 = 13 THEN
      REPORT "R5: true";
    ELSE
      REPORT "R5: false";
    END IF;
    IF r6 = 1 THEN
      REPORT "R6: true";
    ELSE
      REPORT "R6: false";
    END IF;
    IF r7 = 20 THEN
      REPORT "R7: true";
    ELSE
      REPORT "R7: false";
    END IF;
    IF r8 = 1 THEN
      REPORT "R8: true";
    ELSE
      REPORT "R8: false";
    END IF;
    IF r9 = 1 THEN
      REPORT "R9: true";
    ELSE
      REPORT "R9: false";
    END IF;
    IF r10 = 20 THEN
      REPORT "R10: true";
    ELSE
      REPORT "R10: false";
    END IF;
    REPORT "SUBPROGRAM_LOOP_EXIT_DONE";
    WAIT;
  END PROCESS;
END ARCHITECTURE;
