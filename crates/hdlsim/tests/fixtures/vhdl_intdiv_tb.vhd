-- Signed integer division and remainder in both engines: the runtime
-- (variables) and the lowering-time const-eval (constants). The
-- reference arithmetic used to divide the unsigned bit pattern
-- (-123/6 folded to (2^32-123)/6 = 715827862).
library ieee;
use ieee.std_logic_1164.all;

entity tb_intdiv is
end entity;

architecture sim of tb_intdiv is
  -- Const-eval (CE) path: folded at lowering time.
  constant C_Q1 : integer := -123 / 6;
  constant C_Q2 : integer := -123 / -6;
  constant C_Q3 : integer := 123 / -6;
  constant C_R1 : integer := -123 rem 6;
  constant C_R2 : integer := -123 rem -6;
  -- mod carries the divisor's sign (LRM 7.2.5).
  constant C_M1 : integer := -123 mod 6;
  constant C_M2 : integer := 123 mod -6;
begin
  main : process
    -- Runtime path: the same operations on variables.
    variable q1, q2, q3 : integer;
    variable r1, r2 : integer;
    variable m1, m2 : integer;
  begin
    q1 := -123 / 6;
    q2 := -123 / -6;
    q3 := 123 / -6;
    r1 := -123 rem 6;
    r2 := -123 rem -6;
    m1 := -123 mod 6;
    m2 := 123 mod -6;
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
    assert C_M1 = 3 and C_M2 = -3
      report "const mod: " & integer'image(C_M1) & " " & integer'image(C_M2)
      severity error;
    assert m1 = 3 and m2 = -3
      report "var mod: " & integer'image(m1) & " " & integer'image(m2)
      severity error;
    report "PASS: signed integer division" severity note;
    wait;
  end process;
end architecture;
