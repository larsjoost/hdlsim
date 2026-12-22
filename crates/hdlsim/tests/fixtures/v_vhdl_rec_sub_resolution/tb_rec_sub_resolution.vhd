-- Subelement writes into a signal whose type mark is a RESOLVED subtype
-- of a record.
--
-- Rule (IEEE 1076-1993 4.3.2 / 1076-2008 5.6.2): a resolved signal's value
-- is the resolution of its drivers through the record resolution function,
-- per subelement. A write to a field the resolution function does not copy
-- must resolve away — the signal value stays the function's result.
--
-- Reference (Questa 2021.4): R1: DATA='0''0''0''0' (data writes resolve
-- away — the function never copies data), R2: MARK='1''0''1''0' (mark
-- writes appear merged through the 'or'), SUB_RESOLUTION_PASS, 0 errors.
--
-- hdlsim (main, 2026-12-21): R1 reads '1''0''1''0' — subelement writes
-- land in the raw mirror, bypassing the record resolution function.
-- (Undriven subelements of an UNINITIALIZED resolved record also read 'X'
-- under hdlsim vs 'U' under Questa — same bypass family, noted in the PR.)
library ieee;
use ieee.std_logic_1164.all;

package gate_pkg is
  type port_t is (p_none, p_a, p_b, p_c, p_d);
  constant C_PORTS : integer := port_t'pos(port_t'high);

  type port_vec_t is array (1 to C_PORTS) of std_ulogic;
  type port_arr_t is array (natural range <>) of port_vec_t;

  type gate_t is record
    mark : port_vec_t;
    data : std_ulogic_vector(0 to 3);
  end record;

  type gate_arr_t is array (natural range <>) of gate_t;

  function gate_or (w : gate_arr_t) return gate_t;

  subtype gate_res_t is gate_or gate_t;
end package gate_pkg;

package body gate_pkg is
  function gate_or (w : gate_arr_t) return gate_t is
    variable r : gate_t := (mark => (others => '0'), data => (others => '0'));
  begin
    for i in w'range loop
      for j in r.mark'range loop
        r.mark(j) := r.mark(j) or w(i).mark(j);
      end loop;
    end loop;
    return r;
  end function;
end package body gate_pkg;

library ieee;
use ieee.std_logic_1164.all;
use work.gate_pkg.all;

entity tb_rec_sub_resolution is
end entity tb_rec_sub_resolution;

architecture sim of tb_rec_sub_resolution is
  signal gate_i : gate_res_t := (mark => (others => '0'), data => (others => '0'));
begin
  p : process
    variable ok_v : boolean := true;
    variable img_v : string(1 to 12);
  begin
    -- R1: writes into the field the resolution function ignores must
    -- resolve away (the signal value stays the function's '0' result).
    gate_i.data(0) <= '1';
    gate_i.data(2) <= '1';
    wait for 1 ns;
    img_v := std_ulogic'image(gate_i.data(0)) & std_ulogic'image(gate_i.data(1))
      & std_ulogic'image(gate_i.data(2)) & std_ulogic'image(gate_i.data(3));
    report "R1: DATA=" & img_v;
    if img_v /= "'0''0''0''0'" then
      ok_v := false;
    end if;

    -- R2: writes into the merged field appear through the 'or'.
    gate_i.mark(1) <= '1';
    gate_i.mark(3) <= '1';
    wait for 1 ns;
    img_v := std_ulogic'image(gate_i.mark(1)) & std_ulogic'image(gate_i.mark(2))
      & std_ulogic'image(gate_i.mark(3)) & std_ulogic'image(gate_i.mark(4));
    report "R2: MARK=" & img_v;
    if img_v /= "'1''0''1''0'" then
      ok_v := false;
    end if;

    if ok_v then
      report "SUB_RESOLUTION_PASS";
    else
      report "SUB_RESOLUTION_FAIL" severity failure;
    end if;
    wait;
  end process;
end architecture sim;
