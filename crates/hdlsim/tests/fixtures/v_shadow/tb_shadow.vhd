-- Bug 31 fixture: locals must shadow use-visible package homographs.
--
-- Rule (LRM 10.4/11.2): names declared in a process's declarative region
-- have direct visibility and hide homographs imported by a use clause.
-- Both variables below must read back their own values.
--
-- EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
-- EPS=0.25, TAU=2, ACC=2.25. hdlsim resolves the uses of the locals to the
-- package constants instead: epsilon (real vs the real_vec_t constant
-- EPSILON) reads back 'x' and poisons every expression it feeds, and
-- tau_half (real vs the real constant TAU_HALF) silently substitutes the
-- constant's value 1.5708 — no error, a pure wrong-value divergence. This
-- is the shape that corrupted the design's CORDIC stage phase constants
-- (a get_phase-shaped local `epsilon : real` over math_real's EPSILON
-- real-vector table), freezing every pipeline stage at a 4.19x-too-large
-- rotation.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

LIBRARY work;
USE work.shadow_pkg.ALL;

ENTITY tb_shadow IS
END ENTITY tb_shadow;

ARCHITECTURE sim OF tb_shadow IS
BEGIN

  main : PROCESS
    VARIABLE epsilon  : real := 0.25;
    VARIABLE tau_half : real := 2.0;
    VARIABLE acc      : real := 0.0;
  BEGIN
    acc := epsilon + tau_half;

    REPORT "EPS=" & real'image(epsilon);
    REPORT "TAU=" & real'image(tau_half);
    REPORT "ACC=" & real'image(acc);

    ASSERT epsilon = 0.25
      REPORT "shadow: local real corrupted by array constant EPSILON"
      SEVERITY failure;
    ASSERT tau_half = 2.0
      REPORT "shadow: local real substituted with constant TAU_HALF"
      SEVERITY failure;
    ASSERT acc = 2.25
      REPORT "shadow: expression over shadowed locals corrupted"
      SEVERITY failure;

    WAIT;
  END PROCESS;

END ARCHITECTURE sim;
