-- A folded package constant's value must be exact for every read of it.
--
-- Rule (IEEE 1076-2008 package/constant semantics): a package constant
-- initialized with a record aggregate has exactly the declared value; a
-- whole-field read, a sliced field read, and a 'length attribute on the
-- field all observe that same value. The presence of a nested
-- array-of-records sibling field must not change any of them.
--
-- EXPECTED-RED bug spec (reference = Questa 2021.4 on this fixture: all
-- rows pass, exit 0):
-- - R3 (slice of a string field of a record with a nested record-array
--   sibling): hdlsim reads store bytes instead of the folded value, the
--   assert fails, and the R3 report prints raw memory bytes.
-- - R6 ('length of a constant's string field): hdlsim returns an
--   x-marked integer, so integer'image prints "x".
-- R1/R2/R4/R5 are controls: whole-field reads, a standalone string
-- constant's slice, and a variable copy of the field all read correctly
-- under hdlsim — only direct slicing of the constant's field is corrupt.
-- R7-R9 (slice inside a concatenation with integer'image, the nested
-- option record's fields) are pinned by the same run under
-- --no-abort-on-failure.
--
-- Census context: a design parameter package defines register-definition
-- records with long string fields and nested option-record arrays; under
-- hdlsim the derived width constants collapse to 0/garbage and the design's
-- own checkers assert "C_ADDR_WIDTH = 0 is not larger than zero" at t=0.
-- The same source folds and checks cleanly under the reference simulator.

package const_field_slice_pkg is
  subtype name_t is string(1 to 8);

  -- Simple record: scalar + string field (control shape).
  type rec_t is record
    tag  : name_t;
    kind : boolean;
  end record;

  constant C_REC : rec_t := (tag => "Alpha123", kind => true);

  -- Record with a nested array-of-records sibling field.
  type opt_t is record
    active : boolean;
    id     : name_t;
  end record;

  constant C_DEFAULT_OPT : opt_t := (active => false, id => (others => '0'));

  type opt_arr_t is array (natural range <>) of opt_t;

  type wide_t is record
    tag     : name_t;
    options : opt_arr_t(0 to 1);
  end record;

  constant C_WIDE : wide_t :=
    (tag     => "Omega123",
     options => (others => C_DEFAULT_OPT));
  -- Standalone string constant (control shape).
  constant C_STR : name_t := "Delta123";
end package;

library ieee;
use ieee.std_logic_1164.all;
use work.const_field_slice_pkg.all;

entity const_field_slice_tb is
end entity;

architecture sim of const_field_slice_tb is
begin

  main : process
    variable v_tag : name_t := C_WIDE.tag;
    variable v_opt : opt_t := C_WIDE.options(0);
  begin
    -- R1: control — whole-field read of a simple record's string field.
    report "R1: " & C_REC.tag;
    -- R2: control — standalone string constant, sliced.
    report "R2: " & C_STR(1 to 5);
    -- R3: RED — slice of a string field with a nested record-array sibling.
    report "R3: " & C_WIDE.tag(1 to 5);
    -- R4: control — whole-field read of the same field.
    report "R4: " & C_WIDE.tag;
    -- R5: RED — same slice through a variable copy.
    report "R5: " & v_tag(1 to 5);
    -- R6: RED — 'length of a constant's string field.
    report "R6: " & integer'image(C_WIDE.tag'length);
    -- R7: RED — field slice concatenated with integer'image.
    report "R7: " & C_WIDE.tag(1 to 5) & "-" & integer'image(C_WIDE.options'length);

    assert C_REC.tag = "Alpha123"
      report "R1 wrong" severity failure;
    assert C_STR(1 to 5) = "Delta"
      report "R2 wrong" severity failure;
    assert C_WIDE.tag(1 to 5) = "Omega"
      report "R3 wrong" severity failure;
    assert C_WIDE.tag = "Omega123"
      report "R4 wrong" severity failure;
    assert v_tag = "Omega123"
      report "R5 wrong" severity failure;
    assert C_WIDE.tag'length = 8
      report "R6 wrong" severity failure;
    assert C_WIDE.options'length = 2
      report "R7 wrong" severity failure;
    assert v_opt.active = false
      report "R8 wrong" severity failure;
    assert C_WIDE.options(1).id = "00000000"
      report "R9 wrong" severity failure;

    report "CONST_FIELD_SLICE_DONE";
    std.env.finish(0);
  end process;

end architecture;
