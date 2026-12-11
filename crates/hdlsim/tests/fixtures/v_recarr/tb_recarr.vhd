LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.math_real.ALL;
USE work.v_recarr_pkg.ALL;

ENTITY tb_recarr IS
END ENTITY tb_recarr;

ARCHITECTURE sim OF tb_recarr IS
BEGIN
  main : PROCESS
    VARIABLE arr  : cpx_arr_t(0 TO 3);
    VARIABLE r    : cpx_t;
    VARIABLE s    : real := 0.0;
  BEGIN
    arr(0) := cpx_t'(1.0, 0.0);
    arr(1) := cpx_t'(2.0, 0.0);
    arr(2) := cpx_t'(3.0, 0.0);
    arr(3) := cpx_t'(4.0, 0.0);
    -- E1: sequential element stores must all be readable
    REPORT "E1 a0=" & real'image(arr(0).re) & " a1=" & real'image(arr(1).re)
      & " a2=" & real'image(arr(2).re) & " a3=" & real'image(arr(3).re);
    -- E2: element reads as infix operands
    r := arr(0) + arr(1);
    REPORT "E2 add=" & real'image(r.re) & "," & real'image(r.im);
    -- E3: loop field-sum over a local array
    FOR j IN arr'RANGE LOOP
      s := s + arr(j).re;
    END LOOP;
    REPORT "E3 sum=" & real'image(s);
    -- E4: whole-element read from a parameter array
    r := pick_last(arr);
    REPORT "E4 last=" & real'image(r.re) & "," & real'image(r.im);
    -- E5: loop accumulation of element*aggregate into a local record
    r := accumulate(arr);
    REPORT "E5 acc=" & real'image(r.re) & "," & real'image(r.im);
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
