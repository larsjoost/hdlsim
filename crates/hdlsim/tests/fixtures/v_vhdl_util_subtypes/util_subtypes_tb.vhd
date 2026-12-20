-- Bug-spec fixture v_vhdl_util_subtypes: the IEEE 1076.2-1996
-- std_logic_1164 utility subtypes UX01, UX01Z, X01, X01Z must resolve and
-- behave as resolved scalar subtypes of std_ulogic. Vendor packages
-- (Synopsys/Vivado std_logic_misc's AND_REDUCE/OR_REDUCE family) declare
-- their results as UX01, so an IEEE library missing these types fails to
-- compile such packages with "unknown type 'ux01'". Ground truth (Questa
-- 2021.4, see v_vhdl_util_subtypes.rs): R1 r='1', R2 r='0', R3 r='1',
-- R4 r='1', DONE, exit 0.
library ieee;
use ieee.std_logic_1164.all;

entity util_subtypes_tb is
end entity;

architecture sim of util_subtypes_tb is
  signal a : ux01  := '1';
  signal b : x01   := '1';
  signal c : ux01z := '1';
  signal d : x01z  := '1';
begin
  process
    variable r : ux01;
  begin
    -- Resolved-scalar operations on the utility subtypes.
    r := a and b;
    report "R1 r=" & std_ulogic'image(r);
    report "R2 r=" & std_ulogic'image(r xor b);
    report "R3 r=" & std_ulogic'image(r or c);
    report "R4 r=" & std_ulogic'image(r and d);
    report "DONE";
    wait;
  end process;
end architecture;
