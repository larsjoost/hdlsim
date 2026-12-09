-- The operator's own overload set: a record type with a real pair and a
-- bodied "abs" that folds to sqrt(re^2 + im^2). The testbench's ABS call
-- must bind this overload even when a same-name/same-arity conversion
-- from a second package also sits in the function registry.
library ieee;
use ieee.math_real.all;

package shape_pkg is
  type vec2 is record
    re : real;
    im : real;
  end record;

  function to_vec (
    constant re : real;
    constant im : real)
    return vec2;

  function "abs" (
    v : vec2)
    return real;
end package;

package body shape_pkg is
  function to_vec (
    constant re : real;
    constant im : real)
    return vec2 is
  begin
    return (re => re, im => im);
  end function;

  function "abs" (
    v : vec2)
    return real is
  begin
    return sqrt(v.re * v.re + v.im * v.im);
  end function;
end package body;
