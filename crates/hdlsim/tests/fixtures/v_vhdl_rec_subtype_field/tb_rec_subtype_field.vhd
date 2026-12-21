-- A record field typed by a named array type whose index range does not
-- start at 0, where the signal's type mark is a resolved SUBTYPE of the
-- record (LRM 1076 5.3: a subtype has its base's type, so the field's
-- recorded element shape — low bound, direction, element width — must
-- resolve through the subtype mark too).
-- Reference (Questa 2021.4): R1: MARK='1''0''0''1', R2: DATA='0''0''0''0',
-- R3: ACK='0', R4: CNT=0.
-- hdlsim (main, 2026-12-21): panics "attempt to add with overflow" at
-- crates/hdl-sim/src/sim/assign.rs:209 — the field's low bound fell back
-- to 0, the mirrored element window for index 4 folded to -1, and the
-- nested-slice write shifted by a negative offset.
library ieee;
use ieee.std_logic_1164.all;

package dev_pkg is
  type dev_slot_t is (slot_none, slot_a, slot_b, slot_c, slot_d);
  constant C_SLOT_COUNT : integer := dev_slot_t'pos(dev_slot_t'high);

  subtype dev_module_t is dev_slot_t;

  type pulse_vec_t is array (1 to C_SLOT_COUNT) of std_ulogic;
  type pulse_arr_t is array (natural range <>) of pulse_vec_t;

  type dev_rec_t is record
    cnt    : natural;
    mark   : pulse_vec_t;
    data   : std_ulogic_vector(0 to 3);
    ack    : std_ulogic;
  end record;

  type dev_arr_t is array (natural range <>) of dev_rec_t;

  function pulse_or_res (w : dev_arr_t) return dev_rec_t;

  subtype dev_res_t is pulse_or_res dev_rec_t;

  constant DEFAULT_DEV : dev_rec_t := (
    cnt  => 0,
    mark => (others => '0'),
    data => (others => '0'),
    ack  => '0');
end package dev_pkg;

package body dev_pkg is
  function pulse_or_res (w : dev_arr_t) return dev_rec_t is
    variable r : dev_rec_t := (cnt => 0, mark => (others => '0'), data => (others => '0'), ack => '0');
  begin
    for i in w'range loop
      for j in r.mark'range loop
        r.mark(j) := r.mark(j) or w(i).mark(j);
      end loop;
      r.ack := r.ack or w(i).ack;
    end loop;
    return r;
  end function;
end package body dev_pkg;

library ieee;
use ieee.std_logic_1164.all;
use work.dev_pkg.all;

entity fx_rec_subtype_field is
end entity fx_rec_subtype_field;

architecture sim of fx_rec_subtype_field is
  signal dev_i : dev_res_t := DEFAULT_DEV;
begin
  p : process
  begin
    report "R0: COUNT=" & integer'image(C_SLOT_COUNT);
    -- The vendor shape: element writes through the SUBTYPE mark into an
    -- array field whose range starts at 1 — index 1 must land on the
    -- field's first element, index 4 (the subtype's 'high position) on
    -- its last.
    dev_i.mark(dev_module_t'POS(slot_a)) <= '1';
    dev_i.mark(dev_module_t'POS(dev_module_t'high)) <= '1';
    wait for 1 ns;
    report "R1: MARK=" & std_ulogic'image(dev_i.mark(1)) & std_ulogic'image(dev_i.mark(2)) & std_ulogic'image(dev_i.mark(3)) & std_ulogic'image(dev_i.mark(4));
    report "R2: DATA=" & std_ulogic'image(dev_i.data(0)) & std_ulogic'image(dev_i.data(1)) & std_ulogic'image(dev_i.data(2)) & std_ulogic'image(dev_i.data(3));
    report "R3: ACK=" & std_ulogic'image(dev_i.ack);
    report "R4: CNT=" & integer'image(dev_i.cnt);
    wait;
  end process;
end architecture sim;
