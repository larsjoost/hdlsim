-- Regression: the suspend-walk memo's dependence set must be transitive.
--
-- Query A walks m and memoizes its answer together with the designators
-- it consulted (m and the stub x). Query B's walk of f hits the memoized
-- m entry; if that hit does not union m's consulted set into f's, f's
-- entry claims no dependence on x. Registering x's body afterwards then
-- keeps the stale f entry alive, and a later site folds f with the
-- stub's default value (0) instead of the real body's 1.
--
-- Expected output: TOBS=1 (with the union; 0 exposes the stale memo).
package susp2_pkg is
  function x return integer;
  function m return integer;
  function f return integer;
end package;

package body susp2_pkg is
  function m return integer is
  begin
    return x;
  end function;

  function f return integer is
  begin
    return m;
  end function;

  -- Query A: memoizes m (consulted: m, stub x). Folds with the stub's
  -- default because x has no body yet — early-fold semantics.
  constant TA : integer := m;
  -- Query B: walks f, hits the memoized m on the way down.
  constant TB : integer := f;
end package body;

-- The mutation: a body for the same-name stub replaces it in the
-- design-wide registry.
package susp2_xpkg is
  function x return integer;
end package;

package body susp2_xpkg is
  function x return integer is
  begin
    return 1;
  end function;
end package body;

entity tb_suspstale is
end entity;

architecture sim of tb_suspstale is
  -- Query C: after the mutation. Must recompute f from the real bodies.
  constant TOBS : integer := work.susp2_pkg.f;
begin
  process
  begin
    report "TOBS=" & integer'image(TOBS);
    wait;
  end process;
end architecture;
