-- A record operator overload must not leak its record type mark onto an
-- unrelated unit's loop parameter (LRM 1076 §8.9: the loop parameter is a
-- constant of the discrete range's integer type). Record-typed signals of
-- the enclosing architecture and loop-parameter slots live in one id
-- space; a stale mark at the loop parameter's slot id made every operator
-- on the loop variable lower as a call to the record's same-arity
-- overload instead of the predefined integer arithmetic.
--
-- Regressed: `res := k - 1 + 1` inside the loop lowered as "-"(k, 1)
-- dispatched to this package's record "-" body, so the integer arithmetic
-- read the loop variable's bits as a record field and scan() returned
-- garbage.
package loop_shadow_pkg is

  -- Two fields, and the overload deliberately crosses them: its result
  -- is not the predefined integer subtraction of the packed value, which
  -- is what makes a wrong-family dispatch observable.
  type mark_t is record
    a : integer;
    b : integer;
  end record mark_t;

  function "-" (l, r : mark_t) return mark_t;

end package loop_shadow_pkg;

package body loop_shadow_pkg is

  function "-" (l, r : mark_t) return mark_t is
  begin
    return mark_t'(a => l.b - r.a, b => l.a - r.b);
  end function "-";

end package body loop_shadow_pkg;
