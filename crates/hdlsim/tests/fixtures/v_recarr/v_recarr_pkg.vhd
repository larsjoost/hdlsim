LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.math_real.ALL;

PACKAGE v_recarr_pkg IS
  TYPE cpx_t IS RECORD
    re : real;
    im : real;
  END RECORD;

  TYPE cpx_arr_t IS ARRAY (natural RANGE <>) OF cpx_t;

  -- Whole-element copy from a parameter array read by loop index.
  FUNCTION pick_last (
    data : cpx_arr_t)
    RETURN cpx_t;

  -- Loop accumulation of parameter-array elements into a local record.
  FUNCTION accumulate (
    data : cpx_arr_t)
    RETURN cpx_t;
  FUNCTION "+" (
    l, r : cpx_t)
    RETURN cpx_t;

  FUNCTION "*" (
    l, r : cpx_t)
    RETURN cpx_t;
END PACKAGE v_recarr_pkg;

PACKAGE BODY v_recarr_pkg IS
  FUNCTION pick_last (
    data : cpx_arr_t)
    RETURN cpx_t IS
    VARIABLE y : cpx_t;
  BEGIN
    FOR j IN data'RANGE LOOP
      y := data(j);
    END LOOP;
    RETURN y;
  END FUNCTION pick_last;

  FUNCTION accumulate (
    data : cpx_arr_t)
    RETURN cpx_t IS
    VARIABLE y : cpx_t := cpx_t'(0.0, 0.0);
  BEGIN
    FOR j IN data'RANGE LOOP
      y := y + data(j) * cpx_t'(1.0, 0.0);
    END LOOP;
    RETURN y;
  END FUNCTION accumulate;
  FUNCTION "+" (
    l, r : cpx_t)
    RETURN cpx_t IS
  BEGIN
    RETURN cpx_t'(l.re + r.re, l.im + r.im);
  END FUNCTION "+";

  FUNCTION "*" (
    l, r : cpx_t)
    RETURN cpx_t IS
  BEGIN
    RETURN cpx_t'(l.re*r.re - l.im*r.im, l.re*r.im + l.im*r.re);
  END FUNCTION "*";
END PACKAGE BODY v_recarr_pkg;
