-- EXPECTED-RED bug spec: ieee.std_logic_1164's IS_X must be declared with
-- the LRM semantics for std_ulogic and std_ulogic_vector.
--
-- LRM 1076-1993, package std_logic_1164 declares:
--   function IS_X ( s : std_ulogic       ) return boolean;
--   function IS_X ( s : std_ulogic_vector) return boolean;
-- IS_X returns TRUE iff any element of s is 'X' (weak/strong); for a
-- clean '0'/'1' vector it returns FALSE.
--
-- hdlsim's embedded std_logic_1164 subset omits IS_X entirely, and (per
-- the v_vhdl_undef_fn_call spec) the unresolved call silently evaluates
-- to an unknown. Vendor RTL in scope (a BRAM clear FSM, dpram-style)
-- guards its wrap detection with `... AND NOT IS_X(...)`, so the missing
-- function stalls the FSM forever: done never asserts, the clear never
-- completes, and the unit's initialization_done never rises.
--
-- Reference (Questa 2021.4, same file):
--   R1..R4 false/false/false/true, R5 done='1', IS_X_SEMANTICS_PASS
-- hdlsim (main, 2026-12-22):
--   R1..R4 print 'x' (unknown), R5 done='0' — the FSM wraps forever.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity tb_is_x_semantics is
end entity;

architecture sim of tb_is_x_semantics is
  constant W : integer := 5;
  signal clk   : std_ulogic := '0';
  signal reset : std_ulogic;              -- left open, as in the design
  signal sreset_in : std_ulogic;          -- left open, as in the design
  signal init_a : std_ulogic := '0';
  signal init_a_offset : std_ulogic_vector(W - 1 downto 0) := (others => '0');
  signal done  : std_ulogic := '0';
  signal done_addr_a_n_i : std_ulogic_vector(W - 1 downto 0);
  signal offset_addr_a_i : std_ulogic_vector(W - 1 downto 0);
begin

  clk <= not clk after 5 ns;

  stim : process
  begin
    init_a <= '1';
    wait for 10 ns;
    init_a <= '0';
    wait;
  end process;

  -- the dpram-style clear FSM shape: count to NOT(done_addr), then done,
  -- with the IS_X guard the vendor design carries.
  fsm : process (clk, reset)
  begin
    if (reset = '1') then
      done_addr_a_n_i <= (others => '0');
      offset_addr_a_i <= (others => '0');
      done            <= '0';
    elsif (rising_edge(clk)) then
      if (sreset_in = '1') then
        done_addr_a_n_i <= (others => '0');
        offset_addr_a_i <= (others => '0');
        done            <= '0';
      elsif (init_a = '1') then
        done_addr_a_n_i <= not std_ulogic_vector(unsigned'(unsigned(init_a_offset) - 1));
        offset_addr_a_i <= init_a_offset;
        done            <= '0';
      elsif (offset_addr_a_i = not done_addr_a_n_i
             and not is_x(offset_addr_a_i)) then
        done <= '1';
      else
        offset_addr_a_i <= std_ulogic_vector(unsigned'(unsigned(offset_addr_a_i) + 1));
      end if;
    end if;
  end process;

  check : process
    variable r1, r2, r3, r4, r5 : boolean := false;
    variable ok : boolean := true;
  begin
    wait for 20 ns;
    r1 := is_x(std_ulogic'('1'));
    r2 := is_x(std_ulogic'('X'));
    r3 := is_x(std_ulogic_vector'("11111"));
    r4 := is_x(std_ulogic_vector'("1X011"));
    report "R1: is_x('1')=" & boolean'image(r1) & " (expect false)";
    report "R2: is_x('X')=" & boolean'image(r2) & " (expect true)";
    report "R3: is_x(""11111"")=" & boolean'image(r3) & " (expect false)";
    report "R4: is_x(""1X011"")=" & boolean'image(r4) & " (expect true)";
    wait for 400 ns;
    r5 := done = '1';
    report "R5: fsm done=" & std_ulogic'image(done) & " (expect 1)";
    if r1 then ok := false; end if;
    if not r2 then ok := false; end if;
    if r3 then ok := false; end if;
    if not r4 then ok := false; end if;
    if not r5 then ok := false; end if;
    if ok then
      report "IS_X_SEMANTICS_PASS";
    else
      report "IS_X_SEMANTICS_FAIL";
    end if;
    wait;
  end process;
end architecture;
