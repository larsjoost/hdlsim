-- The package body of `pkgbody_demo` (spec in vhdl_pkgbody_spec.vhd). Its
-- file stem does not match the unit name — exactly the shape the stem
-- index missed, leaving `scale_of` bodiless.
package body pkgbody_demo is
  function scale_of (
    data : rec_t;
    constant use_scale : boolean;
    constant width : positive)
    return integer is
    variable x : integer;
  begin
    if use_scale then
      x := data.a * width;
    else
      x := data.a;
    end if;
    return x;
  end function;
end package body;
