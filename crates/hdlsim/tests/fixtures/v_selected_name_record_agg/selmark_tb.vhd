-- A qualified record aggregate must construct its record value for a
-- SELECTED type mark exactly as for a bare one (LRM 1076 7.3.4/8.7: the
-- type mark of a qualified expression resolves like any name — the
-- `work.pkg.mark` spelling names the same declared type as the bare
-- `mark` the use clause makes visible).
--
-- Reference (Questa 2021.4, -2008):
--   SEL_AGG=(4.000000e+00,2.000000e+00)
--   BARE_AGG=(4.000000e+00,2.000000e+00)
--   PASS
-- Regressed: the selected-name form lowered to a 32-bit X literal —
-- unpack returned (x, x).
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

PACKAGE selmark_pkg IS
  CONSTANT C_WORD_W : integer := 32;
  SUBTYPE word_t IS std_ulogic_vector(0 TO C_WORD_W - 1);

  TYPE frame_t IS RECORD
    head : word_t;
    body_w : word_t;
  END RECORD;

  TYPE pair_real_t IS RECORD
    a : real;
    b : real;
  END RECORD;

  FUNCTION decode (r : frame_t) RETURN pair_real_t;
END PACKAGE selmark_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

PACKAGE BODY selmark_pkg IS
  FUNCTION decode (r : frame_t) RETURN pair_real_t IS
  BEGIN
    RETURN pair_real_t'(
      a => real(to_integer(signed(r.head))) * 0.5,
      b => real(to_integer(signed(r.body_w))) * 0.5);
  END FUNCTION decode;
END PACKAGE BODY selmark_pkg;

USE work.selmark_pkg.ALL;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;

ENTITY selmark_tb IS
END ENTITY selmark_tb;

ARCHITECTURE sim OF selmark_tb IS
  FUNCTION mk_word (v : integer) RETURN word_t IS
  BEGIN
    RETURN std_ulogic_vector(to_signed(v, C_WORD_W));
  END FUNCTION;
BEGIN
  main : PROCESS IS
    VARIABLE from_selected : pair_real_t;
    VARIABLE from_bare : pair_real_t;
  BEGIN
    from_selected := decode(work.selmark_pkg.frame_t'(mk_word(8), mk_word(4)));
    REPORT "SEL_AGG=(" & real'image(from_selected.a) & "," & real'image(from_selected.b) & ")";
    from_bare := decode(frame_t'(mk_word(8), mk_word(4)));
    REPORT "BARE_AGG=(" & real'image(from_bare.a) & "," & real'image(from_bare.b) & ")";
    REPORT "PASS";
    std.env.finish;
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
