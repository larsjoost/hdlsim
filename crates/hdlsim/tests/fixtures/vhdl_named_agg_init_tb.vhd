-- Named-index aggregate initializers: `(idx => '1', others => '0')` must
-- place the chosen value at the named element and fill the rest from
-- OTHERS, for signal initializers (both range directions) and constants.
-- When they didn't, the generic fold replicated the OTHERS value across
-- the whole vector — the init silently became all-'0' (no X, no warning).
library ieee;
use ieee.std_logic_1164.all;

entity named_agg_init_tb is
end entity named_agg_init_tb;

architecture sim of named_agg_init_tb is
  constant cv : std_ulogic_vector(3 downto 0) := (1 => '1', others => '0');
  signal sv : std_ulogic_vector(3 downto 0) := (0 => '1', others => '0');
  signal su : std_ulogic_vector(0 to 3) := (2 => '1', others => '0');
begin
  main : process
  begin
    report "cv(1)=" & std_ulogic'image(cv(1));
    report "cv(2)=" & std_ulogic'image(cv(2));
    report "sv(0)=" & std_ulogic'image(sv(0));
    report "sv(1)=" & std_ulogic'image(sv(1));
    report "su(2)=" & std_ulogic'image(su(2));
    report "su(0)=" & std_ulogic'image(su(0));
    wait;
  end process;
end architecture sim;
