-- A unary 'abs' over a record ARRAY whose type mark is a selected name
-- must resolve to the visible array overload (LRM 1076 6.6: operator
-- overloads are selected by the operand's type; 8.7: `work.pkg.mark`
-- names the same declared type as the bare `mark`). The kernel's flat
-- bitwise op over packed record bits has no VHDL meaning here.
--
-- Reference (Questa 2021.4, -2008):
--   ABS_ARR=(1.500000e+00,2.236068e+00)
--   ABS_ELEM=2.236068e+00
--   PASS
-- Regressed: the operand's selected-name mark missed the exact-match
-- compare, the overload never bound, and the flat kernel Abs mangled
-- the packed bits (metavals).
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;

PACKAGE mag_pkg IS
  CONSTANT C_TAG_W : integer := 32;
  CONSTANT C_SCALE : real := 0.25;
  SUBTYPE tag_word_t IS std_ulogic_vector(0 TO C_TAG_W - 1);

  TYPE tag_rec_t IS RECORD
    re : tag_word_t;
    im : tag_word_t;
  END RECORD;

  TYPE tag_arr_t IS ARRAY (integer RANGE <>) OF tag_rec_t;
  TYPE real_arr_t IS ARRAY (integer RANGE <>) OF real;

  FUNCTION "abs" (arr : tag_arr_t) RETURN real_arr_t;
  FUNCTION "abs" (r : tag_rec_t) RETURN real;
END PACKAGE mag_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;

PACKAGE BODY mag_pkg IS
  FUNCTION "abs" (arr : tag_arr_t) RETURN real_arr_t IS
    VARIABLE res : real_arr_t(arr'range);
    VARIABLE a : real;
    VARIABLE b : real;
  BEGIN
    FOR i IN arr'range LOOP
      a := real(to_integer(signed(arr(i).re))) * C_SCALE;
      b := real(to_integer(signed(arr(i).im))) * C_SCALE;
      res(i) := sqrt(a * a + b * b);
    END LOOP;
    RETURN res;
  END FUNCTION "abs";

  FUNCTION "abs" (r : tag_rec_t) RETURN real IS
    VARIABLE a : real := real(to_integer(signed(r.re))) * C_SCALE;
    VARIABLE b : real := real(to_integer(signed(r.im))) * C_SCALE;
  BEGIN
    RETURN sqrt(a * a + b * b);
  END FUNCTION "abs";
END PACKAGE BODY mag_pkg;

USE work.mag_pkg.ALL;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;

ENTITY mag_tb IS
END ENTITY mag_tb;

ARCHITECTURE sim OF mag_tb IS
  SIGNAL s : work.mag_pkg.tag_arr_t(0 TO 1);
  SIGNAL mag_i : real_arr_t(0 TO 1);
  SIGNAL elem_mag : real;
BEGIN
  writer : PROCESS IS
  BEGIN
    s(1).re <= std_ulogic_vector(to_signed(8, C_TAG_W));
    s(1).im <= std_ulogic_vector(to_signed(4, C_TAG_W));
    s(0).re <= std_ulogic_vector(to_signed(6, C_TAG_W));
    s(0).im <= std_ulogic_vector(to_signed(0, C_TAG_W));
    WAIT;
  END PROCESS;

  -- Concurrent array 'abs' over the selected-name array signal.
  mag_i <= "abs"(s);

  elem_mag <= "abs"(s(1));

  main : PROCESS IS
  BEGIN
    WAIT FOR 10 ns;
    REPORT "ABS_ARR=(" & real'image(mag_i(0)) & "," & real'image(mag_i(1)) & ")";
    REPORT "ABS_ELEM=" & real'image(elem_mag);
    REPORT "PASS";
    std.env.finish;
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
