-- VHDL-2008 std.standard MINIMUM/MAXIMUM (predefined for scalar types).
--
-- Rule (IEEE 1076-2008 std.standard implicit declarations): for every
-- scalar type T, std.standard implicitly declares
--   function MINIMUM(L, R: T) return T;   -- returns L when L <= R, else R
--   function MAXIMUM(L, R: T) return T;   -- returns L when L >= R, else R
-- and a user bodied overload with the same signature shadows the builtin
-- (LRM 1076 §11.3 hides only the implicit declaration with the same
-- signature).
--
-- hdlsim defect (fixed by this change): the name resolved nowhere and the
-- call evaluated to X — 0.0 when read in a real context, x in an integer
-- context. tb_float_sin's spectrum checker (`minimum(...)` over the DFT
-- bins) read a 0.0 floor, raised the expected tone level to 40 dB and
-- failed two DFT rows that pass in the reference simulator.
--
-- Reference (Questa 2021.4 on this exact fixture): all rows pass, 0 errors.

ENTITY std_min_max_probe IS
END ENTITY;

ARCHITECTURE sim OF std_min_max_probe IS
BEGIN

  MAIN : PROCESS
  BEGIN
    WAIT FOR 1 ns;
    -- Real rows: numeric comparison, the winning operand's value.
    REPORT "R1: " & real'image(minimum(-30.21, 19.99));   -- -3.021000e+01
    REPORT "R2: " & real'image(maximum(-30.21, 19.99));   -- 1.999000e+01
    REPORT "R3: " & real'image(minimum(3.0, 7.0));        -- 3.000000e+00
    REPORT "R4: " & real'image(minimum(-5.0, 2.0));       -- -5.000000e+00
    -- Integer rows: signed comparison (a negative integer is not a huge
    -- unsigned bit pattern).
    REPORT "R5: " & integer'image(minimum(3, 9));         -- 3
    REPORT "R6: " & integer'image(maximum(3, 9));         -- 9
    REPORT "R7: " & integer'image(minimum(-5, 2));        -- -5
    -- Enumeration rows: positional comparison.
    REPORT "R8: " & boolean'image(minimum(true, false));  -- false
    REPORT "R9: " & boolean'image(maximum(true, false));  -- true
    REPORT "STD_MIN_MAX_DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE;

-- A user bodied overload shadows the builtin for its own signature; the
-- other name keeps resolving to the builtin in the same scope.
ENTITY std_min_max_shadow_probe IS
END ENTITY;

ARCHITECTURE sim OF std_min_max_shadow_probe IS

  -- Deliberately NOT the builtin's semantics: the product.
  FUNCTION maximum(l, r : real) RETURN real IS
  BEGIN
    RETURN l * r;
  END FUNCTION;

BEGIN

  MAIN : PROCESS
  BEGIN
    WAIT FOR 1 ns;
    REPORT "S1: " & real'image(maximum(-30.21, 19.99));   -- -6.038979e+02
    REPORT "S2: " & real'image(minimum(-30.21, 19.99));   -- -3.021000e+01
    REPORT "SHADOW_DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE;
