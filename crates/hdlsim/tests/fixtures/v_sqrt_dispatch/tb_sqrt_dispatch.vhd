-- Bug-spec fixture 23: sqrt(real) overload dispatch.
--
-- Rule (LRM 1076 / IEEE 1076.2): with ieee.math_real in scope, sqrt(real)
-- must call the real square-root function with the argument's value intact,
-- in every context (process statement or function body). The operator on
-- ieee.math_complex's complex type is a distinct overload; a real argument
-- must never be routed to a complex-shaped implementation.
--
-- Reference simulator output:
--   PROC_SQRT=9.950377e-01   (sqrt(0.9901), process context)
--   FUNC_MAG=9.950377e-01    (sqrt(re*re + im*im) inside a function body)
--
-- Current hdlsim output:
--   PROC_SQRT=7.035979e-01   -- equals sqrt((0.9901 + 0)/2): the complex
--                            -- sqrt formula with the re field read as 0,
--                            -- i.e. the 64-bit real dispatched to a
--                            -- complex-sqrt implementation
--   FUNC_MAG=x               -- infinite recursion: the function-body call
--                            -- chain abs > sqrt > complex_to_polar > abs
--                            -- never terminates, 'x' is reported and the
--                            -- simulation aborts with the call-depth guard

LIBRARY ieee;
USE ieee.math_complex.ALL;
USE ieee.math_real.ALL;
USE std.textio.ALL;

ENTITY tb_sqrt_dispatch IS
END ENTITY tb_sqrt_dispatch;

ARCHITECTURE sim OF tb_sqrt_dispatch IS

  FUNCTION mag (re, im : real) RETURN real IS
  BEGIN
    RETURN sqrt(re * re + im * im);
  END FUNCTION mag;

BEGIN

  check : PROCESS
  BEGIN
    REPORT "PROC_SQRT=" & real'image(sqrt(0.9901));
    REPORT "FUNC_MAG=" & real'image(mag(0.99, 0.1));
    WAIT;
  END PROCESS check;

END ARCHITECTURE sim;
