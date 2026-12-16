--
-- neg_pow_probe: integer exponentiation with a negative base (IEEE 1076
-- §4.1 `**`, §7.2 arithmetic operators).
--
-- Rule: for an integer base and non-negative integer exponent, the result
-- is the mathematical power carried in the operand width; overflow wraps
-- (two's complement), so the low bits of the exact result stay
-- defined — a negative base with an odd exponent yields a NEGATIVE
-- result of the correct magnitude.
--
-- Defect (fixed by this change): pow was evaluated as an UNSIGNED
-- checked product on the bit pattern with an all-ones overflow
-- fallback, so every overflowing pow — always, for a negative base —
-- evaluated to -1: (-2)**15 read as -1 instead of -32768. A design
-- conversion chain that clamps through `-2**(w-1)` froze on it (the
-- clamp branch returned -1 for every negative input).
--
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

ENTITY neg_pow_probe IS
END ENTITY neg_pow_probe;

ARCHITECTURE sim OF neg_pow_probe IS

  -- The clamped-conversion shape the defect froze in a design: a width
  -- narrowing limiter whose negative clamp carries `- 2 ** (w - 1)`.
  FUNCTION clamp_extreme (
    arg              : signed;
    CONSTANT c_width : positive)
    RETURN signed IS
  BEGIN
    IF (arg > (2 ** (c_width - 1) - 1)) THEN
      RETURN conv_signed((2 ** (c_width - 1)) - 1, c_width);
    ELSIF (arg < - 2 ** (c_width - 1)) THEN
      RETURN conv_signed(- 2 ** (c_width - 1), c_width);
    END IF;
    RETURN conv_signed(arg, c_width);
  END FUNCTION clamp_extreme;

BEGIN

  main : PROCESS
  BEGIN
    REPORT "R1: " & integer'image(conv_integer(conv_signed(- 2 ** (16 - 1), 16)));
    REPORT "R2: " & integer'image(conv_integer(conv_signed((- 3) ** 3, 16)));
    REPORT "R3: " & integer'image(conv_integer(conv_signed(- 2 ** 31, 32)));
    REPORT "R4: " & integer'image(conv_integer(conv_signed(2 ** 30, 32)));
    REPORT "R5: " &
      integer'image(conv_integer(clamp_extreme(conv_signed(6745, 18), 16)));
    REPORT "R6: " &
      integer'image(conv_integer(clamp_extreme(conv_signed(-3, 18), 16)));
    REPORT "R7: " &
      integer'image(conv_integer(clamp_extreme(conv_signed(-40000, 18), 16)));
    REPORT "R8: " &
      integer'image(conv_integer(clamp_extreme(conv_signed(40000, 18), 16)));
    REPORT "R9: " &
      integer'image(conv_integer(clamp_extreme(conv_signed(-12345, 18), 16)));
    REPORT "NEG_POW_DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE sim;
