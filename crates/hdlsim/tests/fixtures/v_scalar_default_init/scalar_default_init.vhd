-- Scalar default initial values: an un-initialized object takes its
-- subtype's left value (LRM 1076 14.4.2). Differential ground truth:
-- Questa 2021.4 prints the identical line for the same design.
--
--   int=-2147483648 bool=false bit='0' su='U' real=-1.000000e+308
--
-- plain `real` (std.standard range -1.0e308 to 1.0e308), `bit` ('0'),
-- and `std_ulogic` ('U') are the pins; integer/boolean already held.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY scalar_default_init IS
END ENTITY scalar_default_init;

ARCHITECTURE sim OF scalar_default_init IS
  SIGNAL i : integer;
  SIGNAL b : boolean;
  SIGNAL bt : bit;
  SIGNAL su : std_ulogic;
  SIGNAL r : real;
BEGIN
  -- One report at t=0: the initial values as the object reads before any
  -- driver or assignment exists.
  PROCESS (i, b, bt, su, r)
  BEGIN
    REPORT "int=" & integer'image(i) & " bool=" & boolean'image(b) &
      " bit=" & bit'image(bt) & " su=" & std_ulogic'image(su) &
      " real=" & real'image(r) SEVERITY note;
  END PROCESS;
END ARCHITECTURE sim;
