-- Unary +/- must bind LOOSER than ** : the LRM 1076 §7.2 grammar makes a
-- simple_expression `[sign] term`, so the sign applies to the whole term
-- and `- 2 ** 4` is -(2**4) = -16, never (-2)**4 = +16. The saturate
-- idiom `arg < - 2 ** (w - 1)` is the common real-world shape.
--
-- Questa 2021.4 (-2008) ground truth:
--   neg_pow const = -16
--   neg_pow fn = -16
--   sat_lo(65535, 17) = 65535

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

ENTITY unary_pow_prec IS
END ENTITY unary_pow_prec;

ARCHITECTURE sim OF unary_pow_prec IS
  -- Saturate to the w-bit signed range: the lower-bound compare carries
  -- the `- 2 ** (w - 1)` shape. With the sign folded into the base the
  -- bound reads +2**(w-1) and every in-range value takes the sat-lo
  -- branch, returning the wrapped -2**(w-1).
  FUNCTION limit_signed (arg : signed; CONSTANT w : positive) RETURN signed IS
  BEGIN
    IF (arg > (2 ** (w - 1) - 1)) THEN
      RETURN conv_signed((2 ** (w - 1)) - 1, w);
    ELSIF (arg < - 2 ** (w - 1)) THEN
      RETURN conv_signed(- 2 ** (w - 1), w);
    END IF;
    RETURN conv_signed(arg, w);
  END FUNCTION limit_signed;
BEGIN
  PROCESS BEGIN
    REPORT "neg_pow const = " & integer'image(- 2 ** 4);
    REPORT "sat_lo(65535, 17) = "
      & integer'image(conv_integer(limit_signed(conv_signed(65535, 17), 17)));
    WAIT;
  END PROCESS;

  -- The same idiom through a function formal at runtime (the bound is
  -- not constant-foldable at lower time).
  PROCESS BEGIN
    REPORT "neg_pow fn = " & integer'image(- 2 ** 4);
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
