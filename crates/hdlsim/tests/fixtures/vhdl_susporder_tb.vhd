-- The suspend-walk memo (`suspends_cache`) must be invalidated when a
-- subprogram body registers. `c_early` folds through `f_pure` (a real,
-- non-suspending body) and caches "f_pure does not suspend"; a later
-- overload of a DIFFERENT suspending function must not inherit any
-- stale answer, and a suspending callee must refuse the runtime-slot
-- deferral outright (X binding + the not-constant warning), never a
-- silently deferred value that changes mid-simulation.

library ieee;
use ieee.std_logic_1164.all;

entity tb_susporder is
end entity;

architecture behavior of tb_susporder is
  function f(n : integer) return integer is
  begin
    return n * 2;
  end function;

  -- Site 1: walks f, caches its suspend answer, defers the
  -- constant to a runtime slot (value 6 at t=0).
  constant c_early : integer := f(3);

  -- A second overload of the SAME name whose body suspends:
  -- registering it must clear the memo, or site 2 inherits the
  -- stale "f does not suspend" answer and silently defers.
  function f(n : integer; m : integer) return integer is
  begin
    wait for 1 ns;
    return n + m;
  end function;

  -- Site 2: a suspending callee can never back a runtime slot (the
  -- inline body executor would skip the wait and the constant would
  -- change mid-simulation) — X binding with the not-constant warning.
  constant c_late : integer := f(2, 3);
begin
  process
  begin
    report "early=" & integer'image(c_early);
    report "late_is_x=" & std_logic'image(c_late > integer'high);
    wait;
  end process;
end architecture;
