library ieee;
use ieee.std_logic_1164.all;

-- Regression: a procedure-local constant initialized by a function call
-- (not const-evalable at lower time) becomes a runtime slot, and a later
-- declarative item selects its fields (`constant k : integer :=
-- c_desc.index`). The record-type maps used to be installed only by the
-- post-declarative map pass, so the field select saw no record type and
-- fell to plain-name resolution (E0401, or a silent same-name shadow).
entity tb_fnfield is
end entity;

architecture behav of tb_fnfield is
  type desc_t is record
    index        : integer;
    active       : boolean;
    bit_position : integer;
    bit_size     : integer;
  end record;

  constant C_DESC_DEFAULT : desc_t := (0, true, 1, 1);

  function get_desc (
    constant c : desc_t := C_DESC_DEFAULT)
    return desc_t is
  begin
    return c;
  end function;

  procedure put_field (
    constant c_info : in desc_t := C_DESC_DEFAULT;
    constant index  : in integer;
    signal out_v    : out integer) is
    constant C_FIELD_DESCRIPTION : desc_t := get_desc(c_info => c_info);
    constant C_INDEX             : integer := C_FIELD_DESCRIPTION.index;
    constant C_BIT_POSITION      : integer := C_FIELD_DESCRIPTION.bit_position;
    constant C_BIT_SIZE          : integer := C_FIELD_DESCRIPTION.bit_size;
  begin
    report "BP=" & integer'image(C_BIT_POSITION) &
      " BS=" & integer'image(C_BIT_SIZE) &
      " IDX=" & integer'image(C_INDEX);
    if (C_FIELD_DESCRIPTION.active and C_INDEX = index) then
      out_v <= C_BIT_POSITION;
    else
      out_v <= C_BIT_SIZE;
    end if;
  end procedure;

  -- Variable form of the same declare-time hole: a record local whose
  -- field a later declarative constant selects.
  procedure put_field_var (
    constant c_info : in desc_t := C_DESC_DEFAULT;
    signal out_v    : out integer) is
    variable v_desc : desc_t := c_info;
    constant C_VPOS : integer := v_desc.bit_position;
  begin
    out_v <= C_VPOS + 10;
  end procedure;

  signal r1 : integer;
  signal r2 : integer;
begin
  process begin
    put_field(index => 0, out_v => r1);
    put_field_var(out_v => r2);
    wait for 1 ns;
    report "R1=" & integer'image(r1);  -- 1: active and index match -> bit_position
    report "R2=" & integer'image(r2);  -- 11: variable field select + 10
    wait;
  end process;
end architecture;
