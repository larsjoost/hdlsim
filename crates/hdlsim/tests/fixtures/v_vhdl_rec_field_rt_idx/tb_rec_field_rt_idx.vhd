-- A FOR-loop-indexed element write into a record's named-array-type
-- field, where the record signal's type mark is a resolved SUBTYPE.
--
-- Rule (IEEE 1076-1993 8.5 / 1076-2008 10.5): the index expressions of a
-- signal-assignment target are evaluated when the assignment statement
-- executes; inside a for-loop each iteration assigns its own current
-- index. Every iteration's write must land on that iteration's element.
--
-- Reference (Questa 2021.4): R1: LANE='1''0''0''1' (static-index control),
-- R2: LANE='1''0''0''0' (constant-index-in-loop control),
-- R3: LANE='1''1''1''1' (loop writes all land), RT_IDX_FIELD_PASS, 0 errors.
--
-- hdlsim (main, 2026-12-21): R3 reads '0''0''0''X' — every loop-indexed
-- write is dropped (and the out-of-range re-evaluation poisons the last
-- element with X). Mechanism evidence: a one-iteration loop lands its
-- write one element late (the loop counter's exit value), and spacing the
-- iterations with a wait makes all writes land — the driver update
-- re-evaluates the lvalue's index expression at apply time, after the
-- hidden loop-counter signal has advanced, instead of freezing it at
-- assignment time. (Questa 2021.4 SIGSEGVs loading the same shape on an
-- UNRESOLVED record — vendor bug, so the reference uses the resolved
-- subtype shape, which is also the project-relevant one.)
library ieee;
use ieee.std_logic_1164.all;

package beat_pkg is
  type lane_t is (lane_none, lane_a, lane_b, lane_c, lane_d);
  constant C_LANES : integer := lane_t'pos(lane_t'high);

  subtype mod_t is lane_t;

  type lane_vec_t is array (1 to C_LANES) of std_ulogic;
  type lane_arr_t is array (natural range <>) of lane_vec_t;

  type chan_t is record
    idle : natural;
    lane : lane_vec_t;
  end record;

  type chan_arr_t is array (natural range <>) of chan_t;

  function lane_or (w : chan_arr_t) return chan_t;

  subtype chan_res_t is lane_or chan_t;
end package beat_pkg;

package body beat_pkg is
  function lane_or (w : chan_arr_t) return chan_t is
    variable r : chan_t := (idle => 0, lane => (others => '0'));
  begin
    for i in w'range loop
      for j in r.lane'range loop
        r.lane(j) := r.lane(j) or w(i).lane(j);
      end loop;
    end loop;
    return r;
  end function;
end package body beat_pkg;

library ieee;
use ieee.std_logic_1164.all;
use work.beat_pkg.all;

entity tb_rec_field_rt_idx is
end entity tb_rec_field_rt_idx;

architecture sim of tb_rec_field_rt_idx is
  signal chan_i : chan_res_t := (idle => 0, lane => (others => '0'));
begin
  p : process
    variable ok_v : boolean := true;
    variable img_v : string(1 to 12);
  begin
    -- R1: static indexes (control — works today).
    chan_i.lane(1) <= '1';
    chan_i.lane(4) <= '1';
    wait for 1 ns;
    img_v := std_ulogic'image(chan_i.lane(1)) & std_ulogic'image(chan_i.lane(2))
      & std_ulogic'image(chan_i.lane(3)) & std_ulogic'image(chan_i.lane(4));
    report "R1: LANE=" & img_v;
    if img_v /= "'1''0''0''1'" then
      ok_v := false;
    end if;

    -- R2: constant index inside a loop (control — works today).
    chan_i.lane(1) <= '0';
    chan_i.lane(2) <= '0';
    chan_i.lane(3) <= '0';
    chan_i.lane(4) <= '0';
    for k in 1 to C_LANES loop
      chan_i.lane(1) <= '1';
    end loop;
    wait for 1 ns;
    img_v := std_ulogic'image(chan_i.lane(1)) & std_ulogic'image(chan_i.lane(2))
      & std_ulogic'image(chan_i.lane(3)) & std_ulogic'image(chan_i.lane(4));
    report "R2: LANE=" & img_v;
    if img_v /= "'1''0''0''0'" then
      ok_v := false;
    end if;

    -- R3: every loop iteration writes its own element.
    chan_i.lane(1) <= '0';
    chan_i.lane(2) <= '0';
    chan_i.lane(3) <= '0';
    chan_i.lane(4) <= '0';
    for k in 1 to C_LANES loop
      chan_i.lane(k) <= '1';
    end loop;
    wait for 1 ns;
    img_v := std_ulogic'image(chan_i.lane(1)) & std_ulogic'image(chan_i.lane(2))
      & std_ulogic'image(chan_i.lane(3)) & std_ulogic'image(chan_i.lane(4));
    report "R3: LANE=" & img_v;
    if img_v /= "'1''1''1''1'" then
      ok_v := false;
    end if;

    if ok_v then
      report "RT_IDX_FIELD_PASS";
    else
      report "RT_IDX_FIELD_FAIL" severity failure;
    end if;
    wait;
  end process;
end architecture sim;
