-- IEEE math_real UNIFORM in constant initializers: the builtin lowers the
-- call to a `$uniform` kernel op, so a function body seeding from it runs
-- at t=0 const-eval (the constant folds to a real, no W0401) and in a
-- process variable context. L'Ecuyer's combined LCG is deterministic, so
-- uniform(7,3) thrice is a fixed real.

library ieee;
use ieee.math_real.all;

entity uniform_fold_tb is
end entity uniform_fold_tb;

architecture sim of uniform_fold_tb is
  function gen3 return real is
    variable seed1 : positive := 7;
    variable seed2 : positive := 3;
    variable x     : real;
  begin
    uniform(seed1, seed2, x);
    uniform(seed1, seed2, x);
    uniform(seed1, seed2, x);
    return x;
  end function gen3;
  constant c_r : real := gen3;
begin
  main : process
    variable seed1 : positive := 5;
    variable seed2 : positive := 9;
    variable x     : real;
  begin
    report "c_r=" & real'image(c_r);
    uniform(seed1, seed2, x);
    report "proc_x=" & real'image(x);
    wait;
  end process;
end architecture sim;
