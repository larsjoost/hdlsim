-- Runtime-slot constants: an architecture-level constant whose
-- initializer is a design-function call evaluates in a t=0 init process
-- (the lowerer's const-eval cannot run subprogram bodies). Element and
-- whole-object reads must see the computed value. build_lut folds (the
-- evaluator runs loop bodies); big_count exceeds the evaluator's loop
-- guard and binds to a runtime slot — both must be correct at runtime.
library std;
use std.env.all;

entity tb_runtime_const is
end entity;

architecture sim of tb_runtime_const is
  type vec_t is array (natural range <>) of integer;

  function build_lut(n : natural) return vec_t is
    variable v : vec_t(0 to n - 1);
  begin
    for i in 0 to n - 1 loop
      v(i) := i * 3 + 1;
    end loop;
    return v;
  end function;

  constant lut_c : vec_t(0 to 4) := build_lut(5);

  -- Beyond the constant evaluator's iteration guard: the initializer
  -- binds to a runtime slot and the t=0 init process evaluates the call.
  function big_count return natural is
    variable acc : natural := 0;
  begin
    for i in 1 to 200_000 loop
      acc := acc + 1;
    end loop;
    return acc;
  end function;

  constant big_c : natural := big_count;

  signal j   : integer := 2;
  signal got : integer := 0;
  signal sum : integer := 0;
begin
  process
    variable acc : integer := 0;
  begin
    wait for 1 ns;
    got <= lut_c(j);
    for i in 0 to 4 loop
      acc := acc + lut_c(i);
    end loop;
    sum <= acc;
    wait for 1 ns;
    assert (got = 7 and sum = 35 and big_c = 200_000)
      report "runtime-slot const mismatch: got=" & integer'image(got) &
             " sum=" & integer'image(sum) &
             " big_c=" & integer'image(big_c)
      severity failure;
    report "RTCONST PASS";
    finish(0);
  end process;
end architecture;
