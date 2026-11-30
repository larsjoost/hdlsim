-- Real-array element reads decode IEEE-754, for array-of-real
-- constants and array-of-real signals alike (runtime index).
library std;
use std.env.all;

entity tb_real_array_elem is
end entity;

architecture sim of tb_real_array_elem is
  type real_vec_t is array (natural range <>) of real;
  constant lut_c : real_vec_t(0 to 3) := (0.5, 1.5, 2.5, 3.5);
  signal j       : integer := 2;
  signal x_c     : real := 0.0;
  signal x_s     : real := 0.0;
  signal lut_s   : real_vec_t(0 to 3) := (0.25, 0.5, 0.75, 1.0);
begin
  process
  begin
    wait for 1 ns;
    x_c <= lut_c(j);
    x_s <= lut_s(j);
    wait for 1 ns;
    assert (x_c = 2.5 and x_s = 0.75)
      report "real element read mismatch"
      severity failure;
    report "PROBE PASS";
    finish(0);
  end process;
end architecture;
