-- Record operator overloads must dispatch by the operand's type mark
-- (LRM 1076 4.3.3), not by bit width. Here the scalar record and the
-- one-element array of that record have the SAME bit width (128), so a
-- width-based pick cannot tell them apart; only the type mark can. The
-- array overload post-multiplies by a rotation constant (re,im) ->
-- (-im,re), making WHICH overload ran observable in the result, and its
-- element multiply re-enters the scalar overload. Real fields of record
-- variables, formals, and constants decode as IEEE-754, and
-- `real ** integer` is real exponentiation.
package cpx_ops is
  type cpx_t is record
    re, im : real;
  end record cpx_t;
  type cpx_arr_t is array (natural range <>) of cpx_t;

  function "*" (l, r : cpx_t) return cpx_t;
  function "*" (l, r : cpx_arr_t) return cpx_t;
  function half_scale (k : integer) return real;
end package cpx_ops;

package body cpx_ops is
  constant rot_c : cpx_t := (re => 0.0, im => 1.0);

  function "*" (l, r : cpx_t) return cpx_t is
    variable v : cpx_t;
  begin
    v.re := l.re * r.re - l.im * r.im;
    v.im := l.re * r.im + l.im * r.re;
    return v;
  end function "*";

  -- The element multiply must resolve to the record overload above, and
  -- this function's local records (`t0_v`) must not leak their type into
  -- other objects lowered after it in the same module.
  function "*" (l, r : cpx_arr_t) return cpx_t is
    variable t0_v : cpx_t;
  begin
    t0_v := l(0) * r(0);
    return t0_v * rot_c;
  end function "*";

  function half_scale (k : integer) return real is
    variable arg_v : real;
  begin
    arg_v := 4.0;
    return arg_v / (2.0 ** k);
  end function half_scale;
end package body cpx_ops;

use work.cpx_ops.all;
entity tb_record_op is
end entity tb_record_op;

architecture sim of tb_record_op is
begin
  main : process
    variable z1_v  : cpx_t;
    variable z2_v  : cpx_t;
    variable pr_v  : cpx_t;
    variable a1_v  : cpx_arr_t(0 to 0);
    variable a2_v  : cpx_arr_t(0 to 0);
    variable dot_v : cpx_t;
    variable hs_v  : real;
  begin
    -- Field arithmetic on record variables: real fields stay real.
    z1_v := (re => 2.0, im => 3.0);
    z2_v := (re => 4.0, im => 5.0);
    pr_v := z1_v * z2_v;
    assert pr_v.re = -7.0 report "record * re" severity error;
    assert pr_v.im = 22.0 report "record * im" severity error;

    -- Whole-array multiply picks the ARRAY overload (rotated result), and
    -- its element multiply picks the record overload (exact product:
    -- (2,3)*(4,5) = (-7,22), rotated to (-22,-7)).
    a1_v(0) := z1_v;
    a2_v(0) := z2_v;
    dot_v := a1_v * a2_v;
    assert dot_v.re = -22.0 report "array * re" severity error;
    assert dot_v.im = -7.0 report "array * im" severity error;

    -- Real ** integer inside a function body.
    hs_v := half_scale(2);
    assert hs_v = 1.0 report "real ** integer" severity error;

    report "PASS: record operator dispatch";
    wait;
  end process;
end architecture sim;
