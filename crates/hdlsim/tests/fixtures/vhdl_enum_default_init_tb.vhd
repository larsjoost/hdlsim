-- LRM 1076 §14.4.2: the default value of an uninitialized scalar/record
-- signal is its type's left value — for an enumeration type the LEFTMOST
-- literal (position 0). Reads at t=0 (before any driver) must see it, both
-- for a bare enum signal and for enum fields of record signals (nested or
-- not): designs guard on the leftmost literal (e.g. `if t = unknown`),
-- so an X instead silently skips the intended branch.

entity enum_default_init_tb is
end entity enum_default_init_tb;

architecture sim of enum_default_init_tb is
  type unit_t is (unknown, radians, degrees, normalized);
  type inner_t is record
    data : integer;
    unit : unit_t;
  end record;
  type outer_t is record
    data  : integer;
    value : inner_t;
  end record;
  signal s_flat : unit_t;
  signal s_rec  : inner_t;
  signal s_o    : outer_t;
  function img(u : unit_t) return integer is
  begin
    if (u = unknown) then
      return 0;
    elsif (u = radians) then
      return 1;
    else
      return 9;
    end if;
  end function img;
begin
  main : process
    variable v : unit_t;
  begin
    report "s_flat=" & integer'image(img(s_flat));
    report "s_rec.unit=" & integer'image(img(s_rec.unit));
    report "s_o.value.unit=" & integer'image(img(s_o.value.unit));
    v := s_flat;
    if (v = unknown) then
      report "eq: v=unknown";
    else
      report "eq: v=NOT unknown";
    end if;
    wait;
  end process;
end architecture sim;
