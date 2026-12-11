-- Fixture for v_op_overload_dispatch.rs (names invented, written fresh
-- from LRM overload-resolution rules).
--
-- Shape: pkg_c owns an element record type and an element '/' plus a
-- named scale(); pkg_a owns the array-of-record type, an array '/' whose
-- body divides each element, and an array scale(). With both overloads
-- visible, an infix elem_t / real call must bind the element overload
-- (LRM 12.5.2: matching is per-formal on the actual's type), and the
-- array-'/' body's element call must do the same and terminate.
package pkg_c is
  type elem_t is record
    re, im : real;
  end record;
  function "/" (l : elem_t; r : real) return elem_t;
  function scale (a : elem_t; k : real) return elem_t;
end package pkg_c;

package body pkg_c is
  function "/" (l : elem_t; r : real) return elem_t is
  begin
    -- Predefined real division on both components.
    return elem_t'(l.re / r, l.im / r);
  end function "/";

  function scale (a : elem_t; k : real) return elem_t is
  begin
    return elem_t'(a.re * k, a.im * k);
  end function scale;
end package body pkg_c;

package pkg_a is
  use work.pkg_c.all;
  type arr_t is array (natural range <>) of elem_t;
  function "/" (a : arr_t; r : real) return arr_t;
  function scale (a : arr_t; k : real) return arr_t;
end package pkg_a;

package body pkg_a is
  function "/" (a : arr_t; r : real) return arr_t is
    variable x : arr_t(a'range);
  begin
    for i in a'range loop
      x(i) := a(i) / r;  -- element infix call: must pick pkg_c's '/'
    end loop;
    return x;
  end function "/";

  function scale (a : arr_t; k : real) return arr_t is
    variable x : arr_t(a'range);
  begin
    for i in a'range loop
      x(i) := scale(a(i), k);
    end loop;
    return x;
  end function scale;
end package body pkg_a;

library work;
use work.pkg_c.all;
use work.pkg_a.all;

entity tb_op_overload_dispatch is
end entity tb_op_overload_dispatch;

architecture sim of tb_op_overload_dispatch is
  constant c_arr : arr_t(0 to 1) := (0 => (re => 2.0, im => -4.0),
                                     1 => (re => 6.0, im => 8.0));
begin
  main : process
    variable v_elem : elem_t := (re => 1.0, im => 2.0);
    variable v_arr  : arr_t(0 to 1);
  begin
    -- IDX_SCALE (control): a NAMED call with an indexed-name actual
    -- dispatches on the element's type mark. Runs first so it is
    -- independent of the infix cases below.
    v_elem := scale(c_arr(1), 0.5);
    report "IDX_SCALE=(" & real'image(v_elem.re) & "," & real'image(v_elem.im) & ")";

    -- ELEM_DIV: infix elem_t / real with both '/' overloads visible;
    -- the element overload must win.
    v_elem := v_elem / 2.0;
    report "ELEM_DIV=(" & real'image(v_elem.re) & "," & real'image(v_elem.im) & ")";

    -- ARR_DIV: infix arr_t / real; its body's element call must resolve
    -- to the element overload (and the chain must terminate).
    v_arr := c_arr / 2.0;
    report "ARR_DIV=(" & real'image(v_arr(0).re) & "," & real'image(v_arr(0).im)
           & ")(" & real'image(v_arr(1).re) & "," & real'image(v_arr(1).im) & ")";

    report "PASS";
    wait;
  end process;
end architecture sim;
