-- A mixed signed/integer relational must read an upto-directed signed
-- operand correctly (invented names, fresh from the LRM relational rules).
--
-- Rule: for a relational such as `s > 32767` where s is a value of a
-- signed type whose index direction is TO (ascending), the comparison must
-- interpret s as the signed number its bits encode under that direction.
-- An 18-bit signed(0 to 17) holding 7 encodes the integer 7, so
-- `s > 32767` must be FALSE, for every argument-passing context (a
-- concurrent function call, a process-context call) and for every
-- declaration direction of the formal the value flows through.
--
-- Expected (Questa 2021.4, all rows): R1=true R2=true R3=true R4=true
-- R5=true R6=true R7=true R8=true R9=true CMP_INTEGER_UPTO_DONE.
--
-- hdlsim currently mis-evaluates the mixed signed/integer relational when
-- the signed operand is upto-directed: inside a function invoked with a
-- signal-sourced argument, `arg > 32767` with arg = 7 returns TRUE (the
-- operand reads as if its bits were reversed, 7 -> 229376), so a
-- saturating limiter built on it always returns its upper limit (R1-R3),
-- and a bare comparison helper returns 1 instead of 0 (R4-R5) while the
-- inverse relational returns 0 instead of 1 (R6). The
-- direction dependence is confirmed by the controls: the same helper with
-- a downto-directed formal is correct (R7), plain conv_integer of the
-- same value is correct (R8), and the comparison on a constant-initialized
-- upto signal is correct (R9 - the elaboration-time constant path).
--
-- Census context: a floating-point CORDIC unit assembles its signed
-- outputs through `conv_limited_signed(conv_external_data(...))` where the
-- inner function returns an upto-directed signed; under hdlsim the limiter
-- saturates on every sample, the cordic x/y outputs freeze at +32767, the
-- downstream float conversion freezes, and the circular-mode testbench
-- fails 8 checks, while the reference simulator passes the same
-- testbench's arithmetic (its failures are elsewhere).

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

PACKAGE cmp_upto_pkg IS
  TYPE decimal_data_t IS RECORD
    integral : signed(0 TO 17);
    fraction : unsigned(0 TO 6);
  END RECORD;
END PACKAGE cmp_upto_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;
USE work.cmp_upto_pkg.ALL;

ENTITY signed_cmp_integer_upto_probe IS
END ENTITY signed_cmp_integer_upto_probe;

ARCHITECTURE sim OF signed_cmp_integer_upto_probe IS

  CONSTANT G_DATA_WIDTH : positive := 16;

  -- Verbatim shape of the design's saturating limiter: an unconstrained
  -- signed formal (its direction is adopted from the actual, which is the
  -- upto-directed return of conv_external_data below) compared against
  -- integer limits, with the enclosing generic referenced in the returns.
  FUNCTION conv_limited_signed (
    arg                   : signed;
    CONSTANT C_DATA_WIDTH : positive)
    RETURN signed IS
  BEGIN
    IF (arg > (2 ** (C_DATA_WIDTH - 1) - 1)) THEN
      RETURN conv_signed((2 ** (C_DATA_WIDTH - 1)) - 1, C_DATA_WIDTH);
    ELSIF (arg < - 2 ** (C_DATA_WIDTH - 1)) THEN
      RETURN conv_signed(- 2 ** (G_DATA_WIDTH - 1), C_DATA_WIDTH);
    END IF;
    RETURN conv_signed(arg, G_DATA_WIDTH);
  END FUNCTION conv_limited_signed;

  -- Verbatim shape of the design's integral/fraction join: converts both
  -- fields through upto-directed local variables and returns the upto
  -- result.
  FUNCTION conv_external_data (
    integral : signed;
    fraction : unsigned)
    RETURN signed IS
    VARIABLE fraction_v : unsigned(0 TO fraction'length - 1);
    VARIABLE integral_v : signed(0 TO integral'length - 1);
  BEGIN
    fraction_v := fraction;
    integral_v := integral;
    IF (fraction_v(0) = '1') THEN
      integral_v := integral_v + 1;
    END IF;
    RETURN integral_v;
  END conv_external_data;

  -- Minimal mixed comparison: an unconstrained (upto-adopted) signed
  -- formal against an integer literal.
  FUNCTION gt_upto (
    arg   : signed;
    limit : integer)
    RETURN integer IS
  BEGIN
    IF (arg > limit) THEN
      RETURN 1;
    ELSE
      RETURN 0;
    END IF;
  END FUNCTION gt_upto;

  -- Control: the same comparison with a downto-directed formal.
  FUNCTION gt_downto (
    arg   : signed(17 DOWNTO 0);
    limit : integer)
    RETURN integer IS
  BEGIN
    IF (arg > limit) THEN
      RETURN 1;
    ELSE
      RETURN 0;
    END IF;
  END FUNCTION gt_downto;

  -- The inverse mixed comparison, to pin the other relational direction.
  FUNCTION lt_upto (
    arg   : signed;
    limit : integer)
    RETURN integer IS
  BEGIN
    IF (arg < limit) THEN
      RETURN 1;
    ELSE
      RETURN 0;
    END IF;
  END FUNCTION lt_upto;

  SIGNAL r : decimal_data_t;
  SIGNAL y : signed(0 TO G_DATA_WIDTH - 1);
  SIGNAL gi : integer := 0;
  SIGNAL gd : integer := 0;
  SIGNAL done : boolean := false;
  SIGNAL count : integer := 0;
  SIGNAL clk : std_ulogic := '0';

  -- Control: a constant-initialized upto signal (the elaboration-time
  -- constant path).
  CONSTANT c7 : signed(0 TO 17) := conv_signed(7, 18);

BEGIN

  -- Drive the record the way the design's pipeline feeds its output
  -- assembler: fresh values on every rising edge.
  drive : PROCESS (clk)
  BEGIN
    IF rising_edge(clk) THEN
      count <= count + 1;
      r.integral <= conv_signed(count * 1000 + 7, 18);
      r.fraction <= conv_unsigned(count, 7);
    END IF;
  END PROCESS;

  y <= conv_limited_signed(conv_external_data(integral => r.integral,
                                              fraction => r.fraction),
                           G_DATA_WIDTH);

  gi <= gt_upto(r.integral, 32767);
  gd <= gt_downto(r.integral, 32767);

  monitor : PROCESS
    VARIABLE n  : integer := 0;
    VARIABLE vg : integer := 0;
    VARIABLE want : integer := 0;
    VARIABLE lim_ok : boolean := FALSE;
  BEGIN
    FOR k IN 1 TO 3 LOOP
      WAIT UNTIL falling_edge(clk);
      n := n + 1;
      want := (n - 1) * 1000 + 7;

      -- R1..R3: the composed limiter must track the driven integral.
      IF (conv_integer(y) = want) THEN
        REPORT "R1=true" SEVERITY note;
      ELSE
        REPORT "R1=false got=" & integer'image(conv_integer(y)) &
          " want=" & integer'image(want) SEVERITY note;
      END IF;

      -- R4: the concurrent mixed comparison must be false for small
      -- positive values.
      IF (gi = 0) THEN
        REPORT "R4=true" SEVERITY note;
      ELSE
        REPORT "R4=false got=" & integer'image(gi) SEVERITY note;
      END IF;

      -- R5: the same helper from a process context.
      vg := gt_upto(r.integral, 32767);
      IF (vg = 0) THEN
        REPORT "R5=true" SEVERITY note;
      ELSE
        REPORT "R5=false got=" & integer'image(vg) SEVERITY note;
      END IF;

      -- R6: the inverse mixed comparison must be true for a small value
      -- against a large limit.
      vg := lt_upto(r.integral, 32767);
      IF (vg = 1) THEN
        REPORT "R6=true" SEVERITY note;
      ELSE
        REPORT "R6=false got=" & integer'image(vg) SEVERITY note;
      END IF;
    END LOOP;

    -- R7 (control): the downto-directed formal reads the same bits
    -- correctly.
    IF (gd = 0) THEN
      REPORT "R7=true" SEVERITY note;
    ELSE
      REPORT "R7=false got=" & integer'image(gd) SEVERITY note;
    END IF;

    -- R8 (control): plain conv_integer of the same value.
    IF (conv_integer(r.integral) = 2007) THEN
      REPORT "R8=true" SEVERITY note;
    ELSE
      REPORT "R8=false got=" & integer'image(conv_integer(r.integral)) &
        " want=2007" SEVERITY note;
    END IF;

    -- R9 (control): the comparison on a constant-initialized upto signal.
    lim_ok := NOT (c7 > 32767);
    IF (lim_ok) THEN
      REPORT "R9=true" SEVERITY note;
    ELSE
      REPORT "R9=false" SEVERITY note;
    END IF;

    REPORT "CMP_INTEGER_UPTO_DONE" SEVERITY note;
    done <= TRUE;
    WAIT;
  END PROCESS;

  clock : PROCESS
  BEGIN
    WHILE NOT done LOOP
      clk <= '0';
      WAIT FOR 5 ns;
      clk <= '1';
      WAIT FOR 5 ns;
    END LOOP;
    WAIT;
  END PROCESS;

END ARCHITECTURE sim;
