-- Fixture for the `--dump-consts` end-to-end tests: one known constant, a
-- string constant, a generic with a default (overridden in one instance and
-- defaulted in the other), an unset generic, a constant the constant
-- evaluator folds (real exponentiation), one it cannot (a spec-only
-- function has no body to evaluate — the unfolded X binding), and one
-- whose textio-backed initializer the evaluator cannot run: it binds to
-- a runtime slot evaluated in the t=0 init process.
library ieee;
use ieee.std_logic_1164.all;

package dmp_pkg is
  constant C_ANSWER : integer := 42;
  constant C_STR    : string  := "ok";
end package;

package body dmp_pkg is
end package body;

use work.dmp_pkg.all;

entity dmp_unit is
  generic (
    G_W : positive := 8;
    G_X : positive
  );
  port (o : out std_ulogic_vector(0 to G_W - 1));
end entity;

architecture rtl of dmp_unit is
  use std.textio.all;

  constant C_ROOT2 : real := 2.0 ** 0.5;

  function spec_only return natural;

  constant C_UNFOLDABLE : natural := spec_only;

  -- The constant evaluator has no file I/O: the initializer binds to a
  -- runtime slot and the t=0 init process evaluates the call. The data
  -- file is deliberately absent (the dump asserts the binding status,
  -- not the simulated value), so the guard makes the read a no-op.
  impure function first_recorded return natural is
    file f      : text;
    variable st : file_open_status;
    variable l  : line;
    variable v  : natural := 0;
  begin
    file_open(st, f, "vhdl_dump_consts_data.txt", read_mode);
    if st = open_ok then
      if not endfile(f) then
        readline(f, l);
        read(l, v);
      end if;
      file_close(f);
    end if;
    return v;
  end function;

  constant C_RUNTIME : natural := first_recorded;
begin
  o <= (others => '0');
end architecture;

entity dmp_tb is
end entity;

architecture sim of dmp_tb is
  signal a : std_ulogic_vector(0 to 15);
  signal b : std_ulogic_vector(0 to 7);
begin
  u1 : entity work.dmp_unit generic map (G_W => 16) port map (o => a);
  u2 : entity work.dmp_unit port map (o => b);
end architecture;
