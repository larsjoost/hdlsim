-- Regression fixture: CASE over a stdlib to_bitvector(concat) with string
-- choices, the stdlib to_bitvector return order, and an attribute-range
-- local over a shape-bound formal of a different element width.
--
-- Pre-fix failures this pins:
-- 1. std_ulogic's MVL9 enum declaration overrode the builtin 1-bit metabit
--    scalar, so the stdlib's own functions lowered 4-bit formals — the
--    to_bitvector body's `for i in s'range` computed s'length/4 and the
--    CASE selector stayed X forever.
-- 2. A local constrained by a shape-bound formal's attribute range
--    (`bit_vector(s'range)`) fell back to raw low-aligned element
--    addressing and the function returned a reversed vector.
-- 3. The attribute-range local's dynamic width used the base's bit
--    length; with a different element width every element write past the
--    first fell outside the slot (dropped writes / X).

library ieee;
use ieee.std_logic_1164.all;

package tbv_case_pkg is
  type byte_arr_t is array (natural range <>) of bit_vector(0 to 7);
  type i_rec_t is record
    data : integer;
  end record;
  type i_arr_t is array (natural range <>) of i_rec_t;
  function byte_to_int(b : bit_vector(0 to 7)) return integer;
  function widen (arg : byte_arr_t) return i_arr_t;
end package;

package body tbv_case_pkg is
  function byte_to_int(b : bit_vector(0 to 7)) return integer is
    variable acc : integer := 0;
  begin
    for i in b'range loop
      if b(i) = '1' then
        acc := acc * 2 + 1;
      else
        acc := acc * 2;
      end if;
    end loop;
    return acc;
  end function;

  -- Attribute-range local whose element (32-bit integer record) differs
  -- from the base's (8-bit byte): the dynamic width must scale by the
  -- LOCAL's element width, or every write past the first lands outside
  -- the slot.
  function widen (arg : byte_arr_t) return i_arr_t is
    variable result_v : i_arr_t(arg'range);
  begin
    for i in arg'range loop
      result_v(i) := (data => byte_to_int(arg(i)));
    end loop;
    return result_v;
  end function;
end package body;

library ieee;
use ieee.std_logic_1164.all;
use work.tbv_case_pkg.all;

entity tbv_case_tb is
end entity;

architecture sim of tbv_case_tb is
  signal s1 : std_ulogic_vector(0 to 1) := "01";
  signal s2 : std_ulogic_vector(0 to 1) := "10";
  signal q_case : std_ulogic;
  signal q_inv  : std_ulogic;
begin
  -- The design's float_compare shape: a CASE over the concatenated pair
  -- through the stdlib to_bitvector, string choices.
  styler : process (s1, s2)
    variable pair : bit_vector(0 to 3);
  begin
    pair := to_bitvector(s1 & s2);
    case pair(0 to 1) is
      when "01" => q_case <= '1';
      when "10" => q_case <= '0';
      when others => q_case <= 'X';
    end case;
  end process;

  -- The stdlib to_bitvector return: element 0 of the result is the leftmost
  -- source element (ascending bit_vector(0 to 1)).
  inverter : process (s1)
    variable v : bit_vector(0 to 1);
  begin
    v := to_bitvector(s1);
    if v(0) = '0' then
      q_inv <= '1';
    else
      q_inv <= '0';
    end if;
  end process;

  main : process
    variable a : byte_arr_t(0 to 1) := (x"03", x"14");
    variable r : i_arr_t(0 to 1);
  begin
    r := widen(a);
    report "R1=" & integer'image(r(0).data) & " R2=" & integer'image(r(1).data);
    wait for 1 ns;
    report "Q1=" & std_ulogic'image(q_case) & " Q2=" & std_ulogic'image(q_inv);
    wait;
  end process;
end architecture;
