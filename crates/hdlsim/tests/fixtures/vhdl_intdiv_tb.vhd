-- Signed integer division and remainder in both engines: the runtime
-- (variables) and the lowering-time const-eval (constants). The
-- reference arithmetic used to divide the unsigned bit pattern
-- (-123/6 folded to (2^32-123)/6 = 715827862).
library ieee;
use ieee.std_logic_1164.all;

entity tb_intdiv is
end entity;

architecture sim of tb_intdiv is
  -- Const-eval (CE) path: folded at lowering time. Negative right
  -- operands are parenthesized: LRM 1076 §7.1 has no unary minus in the
  -- factor position, so `x / -6` is illegal VHDL (vcom rejects it);
  -- hdlsim tolerates it as an extension but the fixture stays legal.
  constant C_Q1 : integer := -123 / 6;
  constant C_Q2 : integer := (-123) / (-6);
  constant C_Q3 : integer := 123 / (-6);
  constant C_R1 : integer := -123 rem 6;
  constant C_R2 : integer := (-123) rem (-6);
  -- mod carries the divisor's sign (LRM 7.2.5). `-123 mod 6` parses as
  -- -(123 mod 6) = -3: LRM 1076 §7.1 `simple_expression ::= [sign] term`
  -- puts the multiplying operator inside the term, so the sign binds
  -- outside `mod`. The parenthesized form is the true negative dividend.
  constant C_M1 : integer := -123 mod 6;
  constant C_M2 : integer := 123 mod (-6);
  constant C_M3 : integer := (-123) mod 6;
  -- Unsigned (natural) operands take the value-level unsigned arith
  -- path, where rem and mod coincide (LRM 7.2.5).
  constant C_UQ : natural := 123 / 6;
  constant C_UM : natural := 123 mod 6;
  constant C_UR : natural := 123 rem 6;
begin
  main : process
    -- Runtime path: the same operations on variables.
    variable q1, q2, q3 : integer;
    variable r1, r2 : integer;
    variable m1, m2, m3 : integer;
    variable uq, um, ur : natural;
    -- The divider invariant shape: variable operands, so the multiply
    -- sees runtime signal reads and widens to L'LENGTH+R'LENGTH. The
    -- signed multiply of two 32-bit operands pre-extended to the product
    -- width used to store only the low 64 bits of the i128 product in
    -- the widened cell, zero-filling the high half — a negative product
    -- lost its sign bits and `a = b*q + r` compared unequal to the very
    -- dividend it reconstructs (the design divider tb's "Error in
    -- remainder" family).
    variable a_v : integer := -123;
    variable b_v : integer := 6;
  begin
    q1 := -123 / 6;
    q2 := (-123) / (-6);
    q3 := 123 / (-6);
    r1 := -123 rem 6;
    r2 := (-123) rem (-6);
    m1 := -123 mod 6;
    m2 := 123 mod (-6);
    m3 := (-123) mod 6;
    uq := 123 / 6;
    um := 123 mod 6;
    ur := 123 rem 6;
    assert C_Q1 = -20 and C_Q2 = 20 and C_Q3 = -20
      report "const div: " & integer'image(C_Q1) & " " &
             integer'image(C_Q2) & " " & integer'image(C_Q3)
      severity error;
    assert C_R1 = -3 and C_R2 = -3
      report "const rem: " & integer'image(C_R1) & " " & integer'image(C_R2)
      severity error;
    assert q1 = -20 and q2 = 20 and q3 = -20
      report "var div: " & integer'image(q1) & " " &
             integer'image(q2) & " " & integer'image(q3)
      severity error;
    -- rem: the sign follows the dividend (LRM 7.2.5).
    assert r1 = -3 and r2 = -3
      report "var rem: " & integer'image(r1) & " " & integer'image(r2)
      severity error;
    -- mod: the sign follows the divisor (LRM 7.2.5).
    assert C_M1 = -3 and C_M2 = -3 and C_M3 = 3
      report "const mod: " & integer'image(C_M1) & " " &
             integer'image(C_M2) & " " & integer'image(C_M3)
      severity error;
    assert m1 = -3 and m2 = -3 and m3 = 3
      report "var mod: " & integer'image(m1) & " " &
             integer'image(m2) & " " & integer'image(m3)
      severity error;
    -- Unsigned value-level path: rem/mod coincide, div is plain.
    assert C_UQ = 20 and C_UM = 3 and C_UR = 3
      report "const unsigned: " & integer'image(C_UQ) & " " &
             integer'image(C_UM) & " " & integer'image(C_UR)
      severity error;
    assert uq = 20 and um = 3 and ur = 3
      report "var unsigned: " & integer'image(uq) & " " &
             integer'image(um) & " " & integer'image(ur)
      severity error;
    -- Widened-multiply invariant (runtime signal-read operands): the
    -- product must keep its sign bits so the reconstruction holds.
    q1 := a_v / b_v;
    r1 := a_v rem b_v;
    assert a_v = b_v * q1 + r1
      report "widened invariant: " & integer'image(b_v * q1 + r1) &
             " /= " & integer'image(a_v)
      severity error;
    -- Second vector pair with a larger divisor (the design's failing
    -- samples: -123/100 = -1 rem -23).
    b_v := 100;
    q1 := a_v / b_v;
    r1 := a_v rem b_v;
    assert a_v = b_v * q1 + r1
      report "widened invariant 2: " & integer'image(b_v * q1 + r1) &
             " /= " & integer'image(a_v)
      severity error;
    -- Negative control: a genuinely broken remainder must still be
    -- caught by the same comparison.
    assert a_v /= b_v * q1 + (r1 + 1)
      report "negative control: broken remainder compared equal"
      severity error;
    report "PASS: signed integer division" severity note;
    wait;
  end process;
end architecture;
