-- Bug 31 fixture package: exports constants whose names collide
-- (case-insensitively) with the testbench's locals.
--
-- Rule (LRM 10.4/11.2, direct visibility): a name declared in the current
-- declarative region hides any homograph imported by a use clause. A local
-- variable `epsilon : real` therefore shadows a package constant EPSILON
-- exported by shadow_pkg, whatever the constant's type.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

PACKAGE shadow_pkg IS

  TYPE real_vec_t IS ARRAY (natural RANGE <>) OF real;

  -- Unconstrained real-array constant: collides with a local `real`
  -- variable named epsilon (type mismatch must not matter).
  CONSTANT EPSILON : real_vec_t := (0.0, 0.1, 0.2);

  -- Same-type (real) constant: collides with a local `real` variable
  -- named tau_half. The local must win; a silent value substitution is
  -- the failure this guards.
  CONSTANT TAU_HALF : real := 1.5708;

END PACKAGE shadow_pkg;
