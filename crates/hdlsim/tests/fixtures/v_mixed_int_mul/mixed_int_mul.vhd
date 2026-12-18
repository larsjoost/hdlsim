-- A mixed vector x integer `*` follows the vendor `*"(vector, integer)`
-- overload: the result is the VECTOR's own length (the value multiplied,
-- then conv_signed(.., l'length)) — not a widened L+R+1 product. The
-- lowerer emitted the raw kernel multiply, whose widened product is a
-- width the vendor never produced; under the VHDL keep-high rule for
-- length-mismatched assignments a matched-length target still truncated
-- from the widened width and kept padding bits, so
-- `phase_increment_i * channel` landed 0 (the 261-failure
-- tb_multi_phase_generator regression).
--
-- mixed_int_mul.vhd mirrors the DUT shape: a signed vector signal
-- multiplied by an integer generate parameter and by an integer generic
-- constant (the constant folds to a signedness-marked literal), each
-- stored into a same-length signed signal inside the generate. Expected
-- lines are the Questa 2021.4 output for the same design:
--
--   init = 64
--   step = 128
--   lit  = 64
--
-- Regressed (widened product kept high bits / integer-integer muls
-- collateral): init = 0, step = 0, lit = 0 — or the integer x integer
-- literal multiply in the same design truncating early.

library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_arith.all;
use std.env.all;

entity mixed_int_mul is
  generic (
    G_CHANNELS : positive := 2
  );
end entity;

architecture sim of mixed_int_mul is
  signal inc : signed(0 to 9) := "0001000000";  -- 64
  signal s_init : signed(0 to 9);
  signal s_step : signed(0 to 9);
  signal s_lit  : signed(0 to 9);
begin

  chans : for channel in 0 to G_CHANNELS - 1 generate
    signal a_init : signed(0 to 9);
  begin
    a_init <= inc * channel;
    g1 : if (channel = 1) generate
      s_init <= a_init;
    end generate g1;
  end generate chans;

  s_step <= inc * G_CHANNELS;
  s_lit  <= inc * 1;

  rep : process
  begin
    wait for 10 ns;
    report "init = " & integer'image(conv_integer(s_init));
    report "step = " & integer'image(conv_integer(s_step));
    report "lit  = " & integer'image(conv_integer(s_lit));
    std.env.finish;
  end process;

end architecture;
