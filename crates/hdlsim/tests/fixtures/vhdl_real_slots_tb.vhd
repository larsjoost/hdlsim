-- Regression fixture: real-typed subprogram slots and array-return reads.
-- Covers: record-return field reads, record local variables with real
-- fields, unary record operator overloads, qualified positional array
-- aggregates, and array-of-real returns (whole copy, element read,
-- postfix index over zero-formal and one-formal calls).
library ieee;
use ieee.std_logic_1164.all;

entity tb_real_slots is
end entity;

architecture sim of tb_real_slots is
  type pt_t is record
    re : real;
    im : real;
  end record;

  type v_t is record
    val : real;
  end record;

  type r3_t is array (0 to 2) of real;

  signal blob : pt_t := pt_t'(re => 0.0, im => 0.0);
  signal blob_out : v_t;

  -- record return whose fields are read at the call site
  function mk(re : real; im : real) return pt_t is
    variable r : pt_t;
  begin
    r.re := re;
    r.im := im;
    return r;
  end function;

  -- record-typed local variable with real fields
  function local_sum(seed : real) return real is
    variable acc : pt_t;
  begin
    acc.re := seed;
    acc.im := 2.0;
    return acc.re + acc.im;
  end function;

  -- unary operator overload over a user record type
  function "-"(a : v_t) return v_t is
    variable r : v_t;
  begin
    r.val := -a.val;
    return r;
  end function;

  -- array-of-real returns
  function vec3 return r3_t is
  begin
    return (1.0, 2.0, 3.0);
  end function;

  function scale(k : real) return r3_t is
  begin
    return (k, 2.0 * k, 3.0 * k);
  end function;

  function dot3(v : r3_t) return real is
  begin
    return v(0) + v(1) + v(2);
  end function;

  -- abs-style unary overload: the call-site operand is parenthesized,
  -- and the overload must still dispatch to this function rather than
  -- the bitwise builtin
  function "abs"(a : v_t) return v_t is
    variable r : v_t;
  begin
    r.val := a.val;
    if r.val < 0.0 then
      r.val := -r.val;
    end if;
    return r;
  end function;

  -- record-of-real conversion (function return assigned concurrently)
  function to_v(p : pt_t) return v_t is
    variable r : v_t;
  begin
    r.val := p.re + p.im;
    return r;
  end function;
begin
  blob_out <= to_v(blob);
  p : process
    variable c : pt_t;
    variable n : v_t;
    variable q : real;
    variable w : r3_t;
  begin
    c := mk(1.5, 2.5);
    assert abs(c.re - 1.5) < 0.001 report "record return re" severity failure;
    assert abs(c.im - 2.5) < 0.001 report "record return im" severity failure;
    report "PASS: record return fields";

    q := local_sum(10.0);
    assert abs(q - 12.0) < 0.001 report "record local fields" severity failure;
    report "PASS: record local fields";

    n.val := 4.0;
    n := -n;
    assert abs(n.val + 4.0) < 0.001 report "unary record overload" severity failure;
    report "PASS: unary record overload";

    -- parenthesized operand over a record variable
    n.val := 3.0;
    n := abs(n);
    assert abs(n.val - 3.0) < 0.001 report "paren unary record overload" severity failure;
    report "PASS: paren unary record overload";

    -- qualified record aggregate into a record signal, read through a
    -- concurrent function call
    blob <= pt_t'(re => 1.0, im => 2.0);
    wait for 1 ns;
    assert abs(blob.re - 1.0) < 0.001 report "qualified record assign re" severity failure;
    assert abs(blob_out.val - 3.0) < 0.001 report "concurrent record conv" severity failure;
    report "PASS: qualified record signal assign";

    q := dot3(r3_t'(7.0, 8.0, 9.0));
    assert abs(q - 24.0) < 0.001 report "qualified aggregate arg" severity failure;
    report "PASS: qualified positional aggregate";

    w := vec3;
    assert abs(w(1) - 2.0) < 0.001 report "array var copy" severity failure;
    q := vec3(1);
    assert abs(q - 2.0) < 0.001 report "zero-formal call index" severity failure;
    q := scale(2.0)(2);
    assert abs(q - 6.0) < 0.001 report "one-formal call index" severity failure;
    report "PASS: array return reads";
    wait;
  end process;
end architecture;
