-- A whole-field aggregate write into a record signal's vector field.
--
-- Rule (IEEE 1076-1993 8.5 / 1076-2008 10.5 + 7.3.2): an aggregate in a
-- signal assignment assigns each element of the target's vector field its
-- positional value; every element must read back its own value.
--
-- Reference (Questa 2021.4): R1: DATA='0''1''0''1', R2: DATA='0''1''0''1',
-- FIELD_AGGR_PASS, 0 errors.
--
-- hdlsim (main, 2026-12-21): R1 reads '0''0''0''1' — element 1 of the
-- aggregate never lands (the whole-field aggregate write mis-maps one
-- element). Static per-element writes (R2) work.
library ieee;
use ieee.std_logic_1164.all;

package word_pkg is
  type word_t is record
    tag : std_ulogic;
    data : std_ulogic_vector(0 to 3);
  end record;
end package word_pkg;

library ieee;
use ieee.std_logic_1164.all;
use work.word_pkg.all;

entity tb_rec_field_aggr is
end entity tb_rec_field_aggr;

architecture sim of tb_rec_field_aggr is
  signal reg_i : word_t := (tag => '0', data => (others => '0'));
begin
  p : process
    variable ok_v : boolean := true;
    variable img_v : string(1 to 12);
  begin
    -- R1: whole-field aggregate write.
    reg_i.data <= ('0', '1', '0', '1');
    wait for 1 ns;
    img_v := std_ulogic'image(reg_i.data(0)) & std_ulogic'image(reg_i.data(1))
      & std_ulogic'image(reg_i.data(2)) & std_ulogic'image(reg_i.data(3));
    report "R1: DATA=" & img_v;
    if img_v /= "'0''1''0''1'" then
      ok_v := false;
    end if;

    -- R2: static per-element writes (control — works today).
    reg_i.data(0) <= '0';
    reg_i.data(1) <= '0';
    reg_i.data(2) <= '0';
    reg_i.data(3) <= '0';
    reg_i.data(1) <= '1';
    reg_i.data(3) <= '1';
    wait for 1 ns;
    img_v := std_ulogic'image(reg_i.data(0)) & std_ulogic'image(reg_i.data(1))
      & std_ulogic'image(reg_i.data(2)) & std_ulogic'image(reg_i.data(3));
    report "R2: DATA=" & img_v;
    if img_v /= "'0''1''0''1'" then
      ok_v := false;
    end if;

    if ok_v then
      report "FIELD_AGGR_PASS";
    else
      report "FIELD_AGGR_FAIL" severity failure;
    end if;
    wait;
  end process;
end architecture sim;
