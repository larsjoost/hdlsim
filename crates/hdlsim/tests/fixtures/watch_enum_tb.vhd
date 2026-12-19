-- Regression fixture for --watch on an enumeration-indexed array: the
-- element line attributes the changed element by the index type's
-- literal (`flag_i(u_beta)`), not the flat integer position
-- (`flag_i(1)`) — the position is meaningless without the enum's
-- declaration in hand. A numeric-indexed control keeps the integer.
library ieee;
use ieee.std_logic_1164.all;

entity watch_enum_tb is
end entity;

architecture sim of watch_enum_tb is
  type unit_k is (u_alpha, u_beta, u_gamma, u_delta, u_eps);
  type grid_t is array (unit_k) of std_ulogic;
  type vec_t is array (0 to 3) of std_ulogic;
  signal flag_i : grid_t;
  signal vec_i  : vec_t;
begin

  main : process
  begin
    flag_i(u_beta) <= '1';  -- enum-indexed element write
    flag_i(u_eps)  <= '1';  -- enum-indexed element write
    vec_i(2)       <= '1';  -- numeric control
    wait for 10 ns;
    wait;
  end process;

end architecture;
