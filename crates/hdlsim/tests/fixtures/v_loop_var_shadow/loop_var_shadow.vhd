-- The loop parameter is a constant of the discrete range's integer type
-- (LRM 1076 §8.9): arithmetic on it is the predefined integer operator,
-- never a user overload on an unrelated record type. This unit's own
-- record-typed signals share the slot-id space with the loop parameter's
-- slot, and their type marks must not leak onto it.
--
-- Regressed: `res := k - 1 + 1` lowered as "-"(k, 1) and dispatched to
-- loop_shadow_pkg's record "-" body (same arity, same flat width), so
-- scan() returned garbage instead of the differing-bit position.
use work.loop_shadow_pkg.all;

library std;
use std.env.all;

entity loop_var_shadow_probe is
end entity loop_var_shadow_probe;

architecture sim of loop_var_shadow_probe is

  -- Record-typed signals of this architecture: their declared type marks
  -- must stay confined to the signals, never reach the loop parameter
  -- below through the shared id space.
  signal rec0 : mark_t := mark_t'(a => 1, b => 1);
  signal rec1 : mark_t := mark_t'(a => 2, b => 2);
  signal rec2 : mark_t := mark_t'(a => 3, b => 3);
  signal rec3 : mark_t := mark_t'(a => 4, b => 4);
  signal rec4 : mark_t := mark_t'(a => 5, b => 5);
  signal rec5 : mark_t := mark_t'(a => 6, b => 6);
  signal rec6 : mark_t := mark_t'(a => 7, b => 7);
  signal rec7 : mark_t := mark_t'(a => 8, b => 8);
  signal rec8 : mark_t := mark_t'(a => 9, b => 9);
  signal rec9 : mark_t := mark_t'(a => 10, b => 10);

  -- Position of the first bit (scanning down from the left) that differs
  -- from the leftmost bit: pure integer arithmetic on the loop parameter.
  function scan (arg : bit_vector) return integer is
    variable w   : bit_vector(arg'length - 1 downto 0) := arg;
    variable b   : bit;
    variable res : integer := 0;
  begin
    b := w(w'left);
    for k in arg'length - 2 downto 1 loop
      if (w(k) /= b) then
        res := k - 1 + 1;
        exit;
      end if;
    end loop;
    return res;
  end function scan;

begin

  main : process
    variable diff_v : mark_t;
  begin
    -- Controls: the record overload still answers its own type, and the
    -- record signals keep their field reads.
    report "R4: " & integer'image(rec0.a + rec1.a);
    diff_v := rec2 - rec3;
    report "R5: " & integer'image(diff_v.a);
    -- "0101": leftmost '0', bit 2 is the first differing bit -> 2.
    report "R1: " & integer'image(scan(b"0101"));
    -- "1100": leftmost '1', bit 1 is the first differing bit -> 1.
    report "R2: " & integer'image(scan(b"1100"));
    -- "0000": no differing bit -> 0.
    report "R3: " & integer'image(scan(b"0000"));
    report "LOOP_VAR_SHADOW_DONE";
    wait;
  end process;

end architecture sim;
