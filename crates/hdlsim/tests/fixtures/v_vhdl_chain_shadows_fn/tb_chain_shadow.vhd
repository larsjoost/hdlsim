-- A subprogram formal whose name collides with a design-wide (package)
-- function must shadow it for indexed field chains: `slot(i).link.kind`
-- inside a subprogram whose formal is `slot` walks the formal's record
-- elements, never the package function (LRM 10.3 — a directly visible
-- declaration hides a use-clause-visible homograph in its declarative
-- region).
--
-- Regressed: the selected-chain walker refused any root that matched a
-- visible function name, so `slot(i).link.kind` fell to the legacy
-- per-shape handlers, which cover only index + one field — the trailing
-- `.kind` raised `unknown identifier 'kind'`.
--
-- Correct:  R1: kind=main  R2: kind=none — DONE, 0 errors.
--
-- Reference (Questa 2021.4_3, `vsim -c` on this exact fixture):
-- R1: kind=main_k, R2: kind=none_k — Errors: 0, Warnings: 0.

library ieee;
use ieee.std_logic_1164.all;

package link_pkg is
  type kind_t is (none_k, main_k, aux_k);
  type link_t is record
    kind : kind_t;
    num  : natural;
  end record;
  type node_t is record
    link : link_t;
    name : natural;
  end record;
  type node_array_t is array (natural range <>) of node_t;

  -- The homograph: a package function sharing the formal's name.
  function slot(a : node_array_t; k : natural) return link_t;
end package link_pkg;

package body link_pkg is
  function slot(a : node_array_t; k : natural) return link_t is
  begin
    if k < a'length then
      return a(a'left + k).link;
    end if;
    return (none_k, 0);
  end function slot;
end package body link_pkg;

library ieee;
use ieee.std_logic_1164.all;
use work.link_pkg.all;

entity chain_shadow_probe is
end entity chain_shadow_probe;

architecture sim of chain_shadow_probe is
  signal nodes : node_array_t(0 to 1) := ((link => (main_k, 7), name => 1),
                                          (link => (aux_k, 9),  name => 2));
  signal ok : boolean := false;

  -- The formal `slot` shadows link_pkg's `slot` for every name in this
  -- body: the three-level chain reads the formal's elements.
  function first_kind(slot : node_array_t) return kind_t is
    variable k_v : kind_t;
  begin
    if slot(0).link.kind = main_k then
      k_v := slot(0).link.kind;
    else
      k_v := none_k;
    end if;
    return k_v;
  end function first_kind;
begin
  p : process
    variable v : kind_t;
  begin
    v := first_kind(nodes);
    report "R1: kind=" & kind_t'image(v);
    ok <= (v = main_k);
    wait for 1 ns;
    -- The package function keeps working under the shadowed scope.
    report "R2: kind=" & kind_t'image(slot(nodes, 5).kind);
    wait;
  end process;
end architecture sim;
