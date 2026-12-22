-- EXPECTED-RED bug spec: a call to an undefined function must be an
-- analysis error, not a silently-unknown value.
--
-- LRM 1076-1993 10.3/2: a function call resolves against the visible
-- function declarations; if no visible declaration matches the name and
-- parameter profile, the analysis fails. The reference simulator reports
-- (vcom-1136) "Unknown identifier" at compile time.
--
-- hdlsim accepts the call with zero diagnostics and evaluates it to an
-- unknown ('x') value of the expected type. Found while diagnosing the
-- dram_payload_retransmit_fifo acceptance wall: the vendor BRAM clear FSM
-- calls ieee.std_logic_1164's IS_X, which hdlsim's embedded library subset
-- does not declare; the silent unknown made the FSM's wrap condition
-- (`... = NOT done_addr AND NOT IS_X(...)`) never fire, the clear never
-- completed, and the unit test stalled forever waiting for
-- initialization_done.
--
-- Reference (Questa 2021.4, same file):
--   ** Error: (vcom-1136) Unknown identifier "totally_undefined_fn".
-- hdlsim (main, 2026-12-22):
--   `hdlsim check` reports "ok (... 0 diagnostics)", exit 0; a run
--   silently produces unknown values (R1: r image=x).
--
-- The regression asserts that analysis FAILS and names the identifier.

library ieee;
use ieee.std_logic_1164.all;

entity tb_undef_fn_call is
end entity;

architecture sim of tb_undef_fn_call is
  signal v : std_ulogic_vector(4 downto 0) := (others => '1');
begin
  main : process
    variable r : boolean;
  begin
    r := totally_undefined_fn(v);
    report "R1: r image=" & boolean'image(r);
    wait;
  end process;
end architecture;
