-- A slice actual into an overload set must bind by TYPE, not by width.
-- The lowering's call shape binds had no arm for slice actuals: the bind
-- was omitted, so the runtime overload picker had no shape/type mark and
-- a width-exact integer formal hijacked a std_ulogic_vector slice
-- actual (the complex_* census family: conv_float(w(0 to 31)) read the
-- f32's bits as a signed integer, -10.0 became -1054867456).
-- Regression: the std_ulogic_vector overload must win for a slice of a
-- vector object, and the integer overload for a genuine integer actual.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

PACKAGE pb_pkg IS
  FUNCTION f (arg : integer) RETURN integer;
  FUNCTION f (arg : std_ulogic_vector) RETURN integer;
END PACKAGE pb_pkg;

PACKAGE BODY pb_pkg IS
  FUNCTION f (arg : integer) RETURN integer IS
  BEGIN
    RETURN -1; -- the width-exact hijacker's answer
  END FUNCTION f;

  FUNCTION f (arg : std_ulogic_vector) RETURN integer IS
    VARIABLE w : std_ulogic_vector(0 TO arg'length - 1) := arg;
  BEGIN
    -- slice of the unconstrained formal: the census shape
    IF w(0 TO 15) = x"00ff" THEN
      RETURN 1;
    END IF;
    RETURN 1;
  END FUNCTION f;
END PACKAGE BODY pb_pkg;

ENTITY tb_slicebind IS
END ENTITY tb_slicebind;

ARCHITECTURE sim OF tb_slicebind IS
  SIGNAL w64 : std_ulogic_vector(63 DOWNTO 0) := x"00ff00ff00ff00ff";
  SIGNAL ri  : integer := 0;
  SIGNAL rv  : integer := 0;
BEGIN
  ri <= work.pb_pkg.f(24);
  rv <= work.pb_pkg.f(w64(63 DOWNTO 32));

  PROCESS
  BEGIN
    WAIT FOR 10 ns;
    REPORT "SLICEBIND f(vector slice)=" & integer'image(rv) &
      " f(integer)=" & integer'image(ri);
    ASSERT rv = 1 REPORT "slice actual bound the wrong overload: f=" &
      integer'image(rv) & " (expected 1, the std_ulogic_vector overload)" SEVERITY error;
    ASSERT ri = -1 REPORT "integer overload broken: " & integer'image(ri) SEVERITY error;
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
