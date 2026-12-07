-- Regression fixture: the built-in ieee.math_complex package body must
-- run (the spec's bodiless stubs used to answer every call with the
-- return type's default value), qualified positional record aggregates
-- must construct all fields, and record-typed operators must dispatch
-- their user overloads (prefix, operator-designator, and constant
-- operands).

library ieee;
use ieee.math_complex.all;
use ieee.math_real.all;

-- A spec/body pair in one file: the body's definition must replace the
-- spec's bodiless stub in the flattened function pool (a call used to
-- silently return integer's default 0).
package cxmath_p is
  function shrink(x : integer) return integer;
end package;

package body cxmath_p is
  function shrink(x : integer) return integer is
  begin
    return x + 1;
  end function;
end package body;

entity tb_cxmath is
end entity;

architecture sim of tb_cxmath is
  constant c1 : complex := complex'(-10.0, -20.0);
  constant c2 : complex := complex'(10.0, 20.0);

  function img(z : complex) return string is
  begin
    return "(" & real'image(z.re) & ", " & real'image(z.im) & ")";
  end function;
begin
  main : process
    variable n : complex;
  begin
    n := c1 * c2;
    report "mul=" & img(n);
    n := c1 + c2;
    report "add=" & img(n);
    n := c1 / c2;
    report "div=" & img(n);
    n := -c1;
    report "neg=" & img(n);
    report "abs=" & real'image(abs c1);
    -- POLAR_TO_COMPLEX internally calls "ABS"(z), the operator-designator
    -- form over a formal; its result must not be garbage.
    n := polar_to_complex(complex_to_polar(c1));
    report "desig=" & img(n);
    n := sqrt(c2);
    report "sqrt=" & img(n);
    n := log(c2);
    report "log=" & img(n);
    -- A real constant's 64 bits are an IEEE-754 pattern, not an integer:
    -- the `-literal` fold must negate the f64. Folding the bit pattern's
    -- two's-complement read as a real turned `-MATH_PI` into 1.38e19,
    -- every `TEMP <= -MATH_PI` angle-reduction guard into a tautology,
    -- and the design's ARG walk into a 1M-iteration runaway.
    report "negpi=" & real'image(-MATH_PI);
    report "neghalfpi=" & real'image(-MATH_PI_OVER_2);
    -- The angle-reduction walk the broken fold sent into a 1M-iteration
    -- runaway: in-range must early-return, out-of-range must walk ±2π
    -- to the principal branch (-pi, pi].
    report "gpv_in=" & real'image(GET_PRINCIPAL_VALUE(1.7433));
    report "gpv_up=" & real'image(GET_PRINCIPAL_VALUE(10.0));
    report "gpv_down=" & real'image(GET_PRINCIPAL_VALUE(-10.0));
    wait;
  end process;
end architecture;

entity tb_pkgbody is
end entity;

architecture sim of tb_pkgbody is
begin
  main : process
  begin
    report "pkgbody=" & integer'image(shrink(40));
    wait;
  end process;
end architecture;
