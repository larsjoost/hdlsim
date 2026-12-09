-- The registry context: references the competing overload so its
-- package's functions join the same-name candidate pool the testbench's
-- operator lowering consults. Only the testbench is elaborated; this
-- entity is compiled alongside it. Named AFTER the testbench file on
-- the command line so shape_pkg's overloads register first.
library ieee;
use ieee.std_logic_1164.all;

use work.shape_alt_pkg.all;

entity unaryamb_ctx is
end entity;

architecture behavior of unaryamb_ctx is
  signal t : alt_vec;
begin
  process
  begin
    t <= to_vec(0.0, 0.0);
    wait;
  end process;
end architecture;
