-- A subprogram formal whose name collides with a visible function
-- (ieee.math_complex's ARG) must still lower indexed reads as element
-- accesses of the formal: a directly visible declaration hides a
-- use-clause-visible homograph inside the declarative region that
-- declares it (LRM 10.3), so `arg(i)` inside a subprogram whose formal
-- is `arg` is the formal's indexed read, never a call to ARG.
--
-- Regressed: `ABS(arg(i))` lowered as a call to the visible ARG function
-- with the index as its argument, so every magnitude came out as the
-- angle of the index value (0.0 or pi/2) instead of the element
-- magnitude.
library ieee;
use ieee.math_complex.all;
library std;
use std.env.all;

entity formal_shadows_fn_probe is
end entity formal_shadows_fn_probe;

architecture sim of formal_shadows_fn_probe is

  type cx_array_t is array (natural range <>) of complex;

  -- The formal `arg` shadows ieee.math_complex's ARG for every name in
  -- this body: `arg(i)` is the element read, and `ABS(arg(i))` the
  -- element magnitude.
  function magnitudes(arg : cx_array_t) return cx_array_t is
    variable out_v : cx_array_t(arg'range);
  begin
    for i in arg'range loop
      out_v(i) := complex'(abs(arg(i)), 0.0);
    end loop;
    return out_v;
  end function magnitudes;

  -- Control: a differently named formal keeps its indexed reads.
  function magnitudes_ctl(data : cx_array_t) return cx_array_t is
    variable out_v : cx_array_t(data'range);
  begin
    for i in data'range loop
      out_v(i) := complex'(abs(data(i)), 0.0);
    end loop;
    return out_v;
  end function magnitudes_ctl;

  -- Control: the ARG function itself is still callable with a name
  -- argument while a formal of the same name is in scope (a different
  -- subprogram), returning the principal value atan2(im, re).
  function arg_angle(re_v, im_v : real) return real is
    variable z : complex;
  begin
    z := complex'(re_v, im_v);
    return real(arg(z));
  end function arg_angle;

  signal src        : cx_array_t(0 to 3);
  signal mag        : cx_array_t(0 to 3);
  signal mag_ctl    : cx_array_t(0 to 3);
  signal angle      : real;
  signal done       : boolean := false;
begin

  src <= (complex'(3.0, 4.0),
          complex'(0.0, 1.0),
          complex'(1.0e-16, -2.0e-16),
          complex'(0.0, 0.0));

  check : process
  begin
    wait for 1 ns;
    mag     <= magnitudes(src);
    mag_ctl <= magnitudes_ctl(src);
    angle   <= arg_angle(3.0, 4.0);
    wait for 1 ns;
    -- R1-R4: element magnitudes through the shadowed name.
    report "R1: " & real'image(mag(0).re);
    report "R2: " & real'image(mag(1).re);
    report "R3: " & real'image(mag(2).re);
    report "R4: " & real'image(mag(3).re);
    -- R5-R6: control formal, same magnitudes.
    report "R5: " & real'image(mag_ctl(0).re);
    report "R6: " & real'image(mag_ctl(1).re);
    -- R7: the ARG function stays callable (principal value of 3+j4).
    report "R7: " & real'image(angle);
    report "FORMAL_SHADOWS_FN_DONE";
    done <= true;
    wait;
  end process check;

end architecture sim;
