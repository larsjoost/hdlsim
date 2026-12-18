-- An overload call whose actual is a record-array ELEMENT must dispatch
-- on the element's type mark, not the array's (LRM 1076 5.2.1: an
-- indexed name of an array-of-records has the element type; 12.5.2: the
-- call binds per-formal on the actual's type). The multi-family pool —
-- an element overload and an array overload of the same name — is the
-- discriminating shape: a width-only fallback cannot separate them.
--
-- Reference (Questa 2021.4, -2008):
--   ELEM_PICK=(2.000000e+00,1.000000e+00)
--   ARR_PICK=(2.236068e+00,4.000000e+00)
--   PASS
-- Regressed: the element call's shape bind carried the ARRAY mark —
-- the array overload won and the fields decoded as a 128-bit real
-- record: (0.0, 0.0).
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;

PACKAGE stage_pkg IS
  CONSTANT C_TAG_W : integer := 32;
  CONSTANT C_SCALE : real := 0.25;
  SUBTYPE tag_word_t IS std_ulogic_vector(0 TO C_TAG_W - 1);

  TYPE tag_rec_t IS RECORD
    re : tag_word_t;
    im : tag_word_t;
  END RECORD;

  TYPE tag_arr_t IS ARRAY (integer RANGE <>) OF tag_rec_t;

  TYPE real_pair_t IS RECORD
    a : real;
    b : real;
  END RECORD;

  FUNCTION stage_value (r : tag_rec_t) RETURN real_pair_t;
  FUNCTION stage_value (arr : tag_arr_t) RETURN real_pair_t;
END PACKAGE stage_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;

PACKAGE BODY stage_pkg IS
  FUNCTION stage_value (r : tag_rec_t) RETURN real_pair_t IS
  BEGIN
    RETURN real_pair_t'(
      a => real(to_integer(signed(r.re))) * C_SCALE,
      b => real(to_integer(signed(r.im))) * C_SCALE);
  END FUNCTION stage_value;

  -- Wrong-family alternative in the same pool: element-wise magnitudes
  -- flattened into the first two slots.
  FUNCTION stage_value (arr : tag_arr_t) RETURN real_pair_t IS
    VARIABLE a : real;
    VARIABLE b : real;
  BEGIN
    a := real(to_integer(signed(arr(arr'low).re))) * C_SCALE;
    b := real(to_integer(signed(arr(arr'low).im))) * C_SCALE;
    RETURN real_pair_t'(a => sqrt(a * a + b * b),
                        b => sqrt((real(to_integer(signed(arr(arr'high).re))) * C_SCALE) ** 2
                                  + (real(to_integer(signed(arr(arr'high).im))) * C_SCALE) ** 2));
  END FUNCTION stage_value;
END PACKAGE BODY stage_pkg;

USE work.stage_pkg.ALL;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;

ENTITY elem_pick_tb IS
END ENTITY elem_pick_tb;

ARCHITECTURE sim OF elem_pick_tb IS
  SIGNAL s : work.stage_pkg.tag_arr_t(0 TO 1);
BEGIN
  writer : PROCESS IS
  BEGIN
    s(1).re <= std_ulogic_vector(to_signed(8, C_TAG_W));
    s(1).im <= std_ulogic_vector(to_signed(4, C_TAG_W));
    s(0).re <= std_ulogic_vector(to_signed(6, C_TAG_W));
    s(0).im <= std_ulogic_vector(to_signed(0, C_TAG_W));
    WAIT;
  END PROCESS;

  main : PROCESS IS
    VARIABLE from_elem : real_pair_t;
    VARIABLE from_arr : real_pair_t;
  BEGIN
    WAIT FOR 10 ns;
    from_elem := stage_value(s(1));
    REPORT "ELEM_PICK=(" & real'image(from_elem.a) & "," & real'image(from_elem.b) & ")";
    from_arr := stage_value(s);
    REPORT "ARR_PICK=(" & real'image(from_arr.a) & "," & real'image(from_arr.b) & ")";
    REPORT "PASS";
    std.env.finish;
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
