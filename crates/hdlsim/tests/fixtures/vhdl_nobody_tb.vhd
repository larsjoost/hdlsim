-- A spec-only package: subprograms declared without a body. The calls
-- execute the bodiless stub and silently return the return type's default
-- value — the kernel must latch a warning (once per subprogram name) so
-- the silent default is visible in the transcript. Covers both call
-- paths: the function (expression position) and the procedure (statement).

package scale_config_pkg is
  -- Declared without a body.
  function compute_scale_factor(k : integer) return real;
  -- Declared without a body.
  procedure load_config(enable : out boolean);
end package;

library ieee;
use ieee.std_logic_1164.all;
use work.scale_config_pkg.all;

entity tb_nobody is
end entity;

architecture sim of tb_nobody is
begin
  process
    variable v : real;
    variable en : boolean;
  begin
    v := compute_scale_factor(3);
    report "scale=" & real'image(v);
    load_config(en);
    report "enable=" & boolean'image(en);
    wait;
  end process;
end architecture;
