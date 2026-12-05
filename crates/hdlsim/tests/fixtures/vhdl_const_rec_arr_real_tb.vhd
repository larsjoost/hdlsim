library ieee;
use ieee.std_logic_1164.all;

entity tb is
end entity;

architecture sim of tb is
  type rec_t is record
    a : real;
    b : real;
  end record;
  type vec_t is array (0 TO 1) of rec_t;
  -- The error-checker shape: an array-of-record constant table whose
  -- real fields feed reference math.
  constant C : vec_t := (0 => (a => 0.404, b => 0.398), 1 => (a => 0.75, b => 0.703));
begin
  process
    variable x, e : real;
  begin
    x := C(0).a;
    report "x=" & real'image(x);
    report "sub=" & real'image(C(0).a - C(0).b);
    report "mul=" & real'image(C(0).a * 100.0);
    e := C(0).a - 0.398;
    if (e < 0.0001) then
      report "match";
    else
      report "mismatch";
    end if;
    wait;
  end process;
end architecture;
