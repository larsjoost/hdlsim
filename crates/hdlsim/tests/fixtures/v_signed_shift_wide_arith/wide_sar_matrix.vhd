-- Wide-vector right-shift probe (invented names, fresh from the
-- standards).  Pattern: all ones (value -1 for a signed vector) with a
-- single 0 at element 10 of an ascending (0 to N-1) range; each row
-- shifts right by 2 and compares the result against the rule-derived
-- expectation, reporting the first mismatching element index.
--
-- Rule (IEEE 1076.3 ieee.numeric_std): SHIFT_RIGHT(ARG, COUNT) yields,
-- for every element index i of the (direction-agnostic) element
-- sequence: the first COUNT elements are a copy of ARG's leftmost
-- element, and the remaining elements are a copy of ARG shifted COUNT
-- positions toward 'right — for ANY operand width, SIGNED (arithmetic,
-- sign fill) or UNSIGNED (logical, zero fill), either range direction.
-- Rule (IEEE 1076-2008): the infix operator `sra` on a signed vector is
-- the same arithmetic shift.
--
-- Expected (Questa 2021.4, every row): true.
--
-- hdlsim: W1-W5 print false.  For vectors wider than 64 bits the right
-- shift loses the elements that slide across the 64-bit payload
-- boundary (W4/W5: first mismatch at the slide head, element 2) and,
-- for the arithmetic forms, misfills the vacated elements (W1: element
-- 0).  Widths 66/72/80/88/92/96 fail identically; a 65-bit SIGNED
-- arithmetic row was probed and is clean, as is the whole <=64-bit
-- matrix of the signed-shift spec — the control row C1 (64-bit
-- unsigned) pins the widest verified-clean width.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY wide_sar_ascending_97 IS
END ENTITY;

ARCHITECTURE sim OF wide_sar_ascending_97 IS
  SIGNAL w : signed(0 TO 96);
  SIGNAL r : signed(0 TO 96);
BEGIN
  w <= signed'("1111111111011111111111111111111111111111111111111111111111111111111111111111111111111111111111111");

  PROCESS
    VARIABLE exp : std_logic_vector(0 TO 96);
    VARIABLE bad : natural;
    VARIABLE ok  : boolean := true;
  BEGIN
    WAIT FOR 1 ns;
    r <= shift_right(w, 2);
    WAIT FOR 1 ns;
    FOR i IN exp'range LOOP
      IF i < 2 THEN
        exp(i) := w(w'left);            -- sign fill
      ELSE
        exp(i) := w(i - 2);             -- element sequence shifted by 2
      END IF;
    END LOOP;
    FOR i IN exp'range LOOP
      IF r(i) /= exp(i) THEN
        ok  := false;
        bad := i;
        EXIT;
      END IF;
    END LOOP;
    IF ok THEN
      REPORT "W1=true";
    ELSE
      REPORT "W1=false first-mismatch=" & integer'image(bad);
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY wide_sar_descending_97 IS
END ENTITY;

ARCHITECTURE sim OF wide_sar_descending_97 IS
  SIGNAL w : signed(96 DOWNTO 0);
  SIGNAL r : signed(96 DOWNTO 0);
BEGIN
  -- leftmost literal character = element 96 (the sign bit); the cleared
  -- bit sits at element 86 so the slide lands it at 88.
  w <= signed'("1111111111011111111111111111111111111111111111111111111111111111111111111111111111111111111111111");

  PROCESS
    VARIABLE exp : std_logic_vector(96 DOWNTO 0);
    VARIABLE bad : natural;
    VARIABLE ok  : boolean := true;
  BEGIN
    WAIT FOR 1 ns;
    r <= shift_right(w, 2);
    WAIT FOR 1 ns;
    FOR i IN exp'range LOOP
      IF i > 94 THEN
        exp(i) := w(w'left);            -- sign fill (top indices)
      ELSE
        exp(i) := w(i + 2);             -- element sequence shifted by 2
      END IF;
    END LOOP;
    FOR i IN exp'range LOOP
      IF r(i) /= exp(i) THEN
        ok  := false;
        bad := i;
        EXIT;
      END IF;
    END LOOP;
    IF ok THEN
      REPORT "W2=true";
    ELSE
      REPORT "W2=false first-mismatch=" & integer'image(bad);
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY wide_sar_operator_97 IS
END ENTITY;

ARCHITECTURE sim OF wide_sar_operator_97 IS
  SIGNAL w : signed(0 TO 96);
  SIGNAL r : signed(0 TO 96);
BEGIN
  w <= signed'("1111111111011111111111111111111111111111111111111111111111111111111111111111111111111111111111111");

  PROCESS
    VARIABLE exp : std_logic_vector(0 TO 96);
    VARIABLE bad : natural;
    VARIABLE ok  : boolean := true;
  BEGIN
    WAIT FOR 1 ns;
    r <= w sra 2;
    WAIT FOR 1 ns;
    FOR i IN exp'range LOOP
      IF i < 2 THEN
        exp(i) := w(w'left);            -- sign fill
      ELSE
        exp(i) := w(i - 2);             -- element sequence shifted by 2
      END IF;
    END LOOP;
    FOR i IN exp'range LOOP
      IF r(i) /= exp(i) THEN
        ok  := false;
        bad := i;
        EXIT;
      END IF;
    END LOOP;
    IF ok THEN
      REPORT "W3=true";
    ELSE
      REPORT "W3=false first-mismatch=" & integer'image(bad);
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY wide_shr_unsigned_97 IS
END ENTITY;

ARCHITECTURE sim OF wide_shr_unsigned_97 IS
  SIGNAL u : unsigned(0 TO 96);
  SIGNAL r : unsigned(0 TO 96);
BEGIN
  u <= unsigned'("1111111111011111111111111111111111111111111111111111111111111111111111111111111111111111111111111");

  PROCESS
    VARIABLE exp : std_logic_vector(0 TO 96);
    VARIABLE bad : natural;
    VARIABLE ok  : boolean := true;
  BEGIN
    WAIT FOR 1 ns;
    r <= shift_right(u, 2);
    WAIT FOR 1 ns;
    FOR i IN exp'range LOOP
      IF i < 2 THEN
        exp(i) := '0';                  -- logical zero fill
      ELSE
        exp(i) := u(i - 2);             -- element sequence shifted by 2
      END IF;
    END LOOP;
    FOR i IN exp'range LOOP
      IF r(i) /= exp(i) THEN
        ok  := false;
        bad := i;
        EXIT;
      END IF;
    END LOOP;
    IF ok THEN
      REPORT "W4=true";
    ELSE
      REPORT "W4=false first-mismatch=" & integer'image(bad);
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY wide_shr_unsigned_65 IS
END ENTITY;

ARCHITECTURE sim OF wide_shr_unsigned_65 IS
  SIGNAL u : unsigned(0 TO 64);
  SIGNAL r : unsigned(0 TO 64);
BEGIN
  u <= unsigned'("11111111110111111111111111111111111111111111111111111111111111111");

  PROCESS
    VARIABLE exp : std_logic_vector(0 TO 64);
    VARIABLE bad : natural;
    VARIABLE ok  : boolean := true;
  BEGIN
    WAIT FOR 1 ns;
    r <= shift_right(u, 2);
    WAIT FOR 1 ns;
    FOR i IN exp'range LOOP
      IF i < 2 THEN
        exp(i) := '0';                  -- logical zero fill
      ELSE
        exp(i) := u(i - 2);             -- element sequence shifted by 2
      END IF;
    END LOOP;
    FOR i IN exp'range LOOP
      IF r(i) /= exp(i) THEN
        ok  := false;
        bad := i;
        EXIT;
      END IF;
    END LOOP;
    IF ok THEN
      REPORT "W5=true";
    ELSE
      REPORT "W5=false first-mismatch=" & integer'image(bad);
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY wide_shr_unsigned_64 IS
END ENTITY;

ARCHITECTURE sim OF wide_shr_unsigned_64 IS
  SIGNAL u : unsigned(0 TO 63);
  SIGNAL r : unsigned(0 TO 63);
BEGIN
  u <= unsigned'("1111111111011111111111111111111111111111111111111111111111111111");

  PROCESS
    VARIABLE exp : std_logic_vector(0 TO 63);
    VARIABLE bad : natural;
    VARIABLE ok  : boolean := true;
  BEGIN
    WAIT FOR 1 ns;
    r <= shift_right(u, 2);
    WAIT FOR 1 ns;
    FOR i IN exp'range LOOP
      IF i < 2 THEN
        exp(i) := '0';                  -- logical zero fill
      ELSE
        exp(i) := u(i - 2);             -- element sequence shifted by 2
      END IF;
    END LOOP;
    FOR i IN exp'range LOOP
      IF r(i) /= exp(i) THEN
        ok  := false;
        bad := i;
        EXIT;
      END IF;
    END LOOP;
    IF ok THEN
      REPORT "C1=true";
    ELSE
      REPORT "C1=false first-mismatch=" & integer'image(bad);
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE;
