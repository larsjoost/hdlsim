-- Regression fixture: conv_integer over a signed-typed operand must
-- sign-extend in every context. Inside a function body the operand is a
-- frame slot with no type metadata, so the conversion used to read the
-- two's-complement bits unsigned — conv_integer of a 10-bit signed -107
-- returned +917, and the design's CORDIC phase decode turned every
-- negative phase into 2*pi - |phase|. The lowering now marks the operand
-- signed at the call site (the shape a `signed(x)` conversion lowers to).

library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_arith.all;
use ieee.math_real.all;

entity tb_convint is
end entity;

architecture sim of tb_convint is
  -- The constant shape: a signed-typed constant.
  constant c_neg : signed(0 to 9) := conv_signed(-107, 10);

  -- The design's CORDIC shape: conv_integer over a signed FORMAL and
  -- over a call returning signed (CORDIC_PI).
  function phase_of(ph : signed) return real is
    variable pi_v : signed(0 to 9);
    variable n_v  : integer;
  begin
    pi_v     := (others => '1');
    pi_v(0)  := '0';
    n_v      := conv_integer(ph);
    return MATH_PI * real(n_v) / real(conv_integer(pi_v) + 1);
  end function;

  -- A call returning signed (the call-operand shape).
  function mk_signed return signed is
  begin
    return conv_signed(-107, 10);
  end function;
begin
  main : process
    variable ph10 : signed(0 to 9);
    variable un10 : unsigned(0 to 9);
  begin
    ph10 := conv_signed(-107, 10);
    -- Same bits as the signed -107, declared unsigned: the control that
    -- must keep reading unsigned (917), proving the marker is not applied
    -- indiscriminately.
    un10 := conv_unsigned(917, 10);
    report "formal=" & real'image(phase_of(ph10));
    report "callret=" & integer'image(conv_integer(mk_signed));
    report "const=" & integer'image(conv_integer(c_neg));
    report "var=" & integer'image(conv_integer(ph10));
    report "uns=" & integer'image(conv_integer(un10));
    wait;
  end process;
end architecture;
