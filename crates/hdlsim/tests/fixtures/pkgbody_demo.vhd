-- Regression fixture: a package spec in its own file, its body in a file
-- whose stem differs from the unit name (unit `pkgbody_demo`, file
-- `vhdl_pkgbody_body.vhd`). The stem-based library index cannot see the
-- body file, so unit resolution used to stop at the spec and every
-- subprogram the body defines ran bodiless (silently returning the
-- return type's default).
package pkgbody_demo is
  type rec_t is record
    a : integer;
  end record;

  function scale_of (
    data : rec_t;
    constant use_scale : boolean;
    constant width : positive)
    return integer;
end package;
