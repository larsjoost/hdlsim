-- Port association with a record-FIELD actual (`q => r.unit`): the child
-- port is not a bare signal, so elaboration bridges it through a hidden
-- signal plus a copy assign. The bridge must start at the actual's own
-- default value, not X — an X-defaulted bridge injects a t=0 transient
-- that readers between elaboration and the first copy observe as X, which
-- then poisons downstream unit checks (the math-design q_i failure class).
-- The first report runs in the same delta as elaboration, before the
-- conv's driver propagates: it observes the bridge's mirrored init (the
-- field's LRM default, position 0), never X.

library ieee;
use ieee.std_logic_1164.all;

package port_field_bridge_pkg is
  type unit_e is (unknown, radians, degrees);
  type rec_t is record
    data : std_ulogic_vector(15 downto 0);
    unit : unit_e;
  end record;
end package port_field_bridge_pkg;

library ieee;
use ieee.std_logic_1164.all;
use work.port_field_bridge_pkg.all;

entity port_field_bridge_conv is
  port (q : out unit_e);
end entity port_field_bridge_conv;

architecture rtl of port_field_bridge_conv is
begin
  q <= radians;
end architecture rtl;

library ieee;
use ieee.std_logic_1164.all;
use work.port_field_bridge_pkg.all;

entity port_field_bridge_tb is
end entity port_field_bridge_tb;

architecture sim of port_field_bridge_tb is
  signal r        : rec_t;
  signal q_direct : unit_e;
begin
  conv_1 : entity work.port_field_bridge_conv port map (q => r.unit);
  conv_2 : entity work.port_field_bridge_conv port map (q => q_direct);
  main : process
  begin
    report "t0_pos=" & integer'image(unit_e'pos(r.unit));
    wait for 1 ns;
    report "t1_pos=" & integer'image(unit_e'pos(r.unit));
    report "t1_qd=" & integer'image(unit_e'pos(q_direct));
    wait;
  end process;
end architecture sim;
