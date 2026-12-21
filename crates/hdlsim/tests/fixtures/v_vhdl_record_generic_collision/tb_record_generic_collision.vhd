-- A record-typed generic with its distinguishing bits above bit 64 must
-- key one parameter variant per distinct value. Two instances of the same
-- entity bind different records whose low 64 bits are equal: truncating
-- the variant key to the low word collides both bindings onto the first
-- variant, and the second instance runs the first instance's record.
--
-- Correct: RECVAR a=11111111, RECVAR b=22222222.
-- Collision (bug): both print 11111111.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

package box_pkg is
  type box_t is record
    mode : natural;               -- 32 bits, equal in both payloads
    tag  : unsigned(95 downto 0); -- distinguishing bits above bit 64
  end record;
  constant BOX_ALPHA : box_t :=
    (mode => 1, tag => X"111111110000000000000000");
  constant BOX_BETA : box_t :=
    (mode => 1, tag => X"222222220000000000000000");
end package box_pkg;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.box_pkg.all;

entity box_relay is
  generic (G_BOX : box_t := BOX_ALPHA);
  port (signal tag_hi : out std_logic_vector(31 downto 0));
end entity box_relay;

architecture rtl of box_relay is
begin
  tag_hi <= std_logic_vector(G_BOX.tag(95 downto 64));
end architecture rtl;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.box_pkg.all;

entity fx_recvar is
end entity fx_recvar;

architecture sim of fx_recvar is
  signal tag_a : std_logic_vector(31 downto 0);
  signal tag_b : std_logic_vector(31 downto 0);
begin
  u_a : entity work.box_relay
    generic map (G_BOX => BOX_ALPHA)
    port map (tag_hi => tag_a);

  u_b : entity work.box_relay
    generic map (G_BOX => BOX_BETA)
    port map (tag_hi => tag_b);

  check : process
  begin
    wait for 1 ns;
    report "RECVAR a=" & to_hstring(tag_a);
    report "RECVAR b=" & to_hstring(tag_b);
    std.env.finish(0);
    wait;
  end process;
end architecture sim;
