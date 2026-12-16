-- Invented regression fixture: a record-typed value that comes out of a
-- LIBRARY-package function call must carry its type for the operations
-- that consume it. Two rules (LRM 12.5.2 overload feasibility before the
-- return-type read; LRM 8.6 selected names on call results):
--
--   R1  field select of a library-call result reads the selected field
--       (`exp(z).re` is cos(1.0), not the unknown-value placeholder)
--   R2  a record operator over a library-call result runs the package's
--       overload (`0.1 * exp(z)` scales both fields), not a native
--       operator over the packed record bits
--   R3  a qualified aggregate actual carries its qualification mark
--       (`exp(complex'(re => 0.0, im => phi))` is (1, phi), not zeros)
--   R4  a library-call result in a concurrent assignment settles the
--       same as the variable form
--
-- Red before the fix: R1 printed x, R2/R3 printed record-bit garbage,
-- R4 printed (0, 0).
library ieee;
use ieee.math_complex.exp;
use ieee.math_complex.complex;
use ieee.math_complex."*";
use ieee.math_real.all;

entity call_result_ops_probe is
end entity call_result_ops_probe;

library ieee;
use ieee.math_complex.exp;
use ieee.math_complex.complex;
use ieee.math_complex."*";
use ieee.math_real.all;

architecture sim of call_result_ops_probe is
  signal out_sel : complex;
begin

  main : process
    variable zv : complex := complex'(re => 0.0, im => 1.0);
    variable vc : complex;
  begin
    wait for 1 ns;
    -- R1: field select of a library-call result.
    report "R1_SEL=" & real'image(exp(zv).re);
    -- R2: record operator over a library-call result (name actual).
    vc := 0.1 * exp(zv);
    report "R2_MUL=" & real'image(vc.re) & "," & real'image(vc.im);
    -- R3: qualified aggregate actual, variable context.
    vc := 0.1 * exp(complex'(re => 0.0, im => 0.0));
    report "R3_AGG0=" & real'image(vc.re) & "," & real'image(vc.im);
    vc := 0.1 * exp(complex'(re => 0.0, im => 1.5707963267948966));
    report "R3_AGGI=" & real'image(vc.re) & "," & real'image(vc.im);
    -- R4: concurrent assignment over the same shape.
    out_sel <= 0.1 * exp(complex'(re => 0.0, im => 0.0));
    wait for 2 ns;
    report "R4_CONCUR=" & real'image(out_sel.re) & "," & real'image(out_sel.im);
    report "R_DONE";
    wait;
  end process;

end architecture sim;
