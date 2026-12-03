-- Regression: constrained `string`/vector objects must report element-unit
-- 'length/'low/'high with their declared bounds (a string's 'length is its
-- character count, not its bit width), and character literals from the
-- std_logic alphabet ('H', 'X', 'U', ...) assigned to string elements must
-- be 8-bit ASCII text, not 1-bit std_logic values. Covers signals, ports,
-- process variables, and function locals with static and dynamic
-- constraints.
library ieee;
use ieee.std_logic_1164.all;

entity strattr_tb is
  port (p : in std_logic_vector(5 downto 1));
end entity;

architecture sim of strattr_tb is
  signal s : string(1 to 8) := "ABCDEFGH";
  signal v : std_logic_vector(5 downto 1) := "10110";
  signal slv8 : std_logic_vector(7 downto 0) := "10110010";

  function local_str(slv : in std_logic_vector) return string is
    variable j : integer := slv'length;
    variable str : string(slv'length downto 1);
  begin
    for i in slv'high downto slv'low loop
      case slv(i) is
        when '0' => str(j) := '0';
        when '1' => str(j) := '1';
        when 'X' => str(j) := 'X';
        when 'U' => str(j) := 'U';
        when others => str(j) := 'X';
      end case;
      j := j - 1;
    end loop;
    return str;
  end function;
begin
  process
    variable sv : string(1 to 8);
    variable t : string(1 to 4);
  begin
    -- Signal attributes in element units with declared bounds.
    assert s'length = 8 and s'low = 1 and s'high = 8
      report "string signal attrs wrong" severity error;
    assert v'length = 5 and v'low = 1 and v'high = 5
      report "vector signal attrs wrong" severity error;
    assert p'length = 5 and p'low = 1 and p'high = 5
      report "vector port attrs wrong" severity error;
    -- Process variable with a static constraint.
    sv := "        ";
    assert sv'length = 8 report "string var 'length wrong" severity error;
    sv(8) := 'H'; -- std_logic-alphabet char must land as ASCII 'H' (72).
    sv(1) := 'X'; -- ... and 'X' as ASCII 'X' (88), not a 1-bit X.
    assert sv(8) = 'H' and sv(1) = 'X'
      report "char literal element write wrong" severity error;
    t := "    ";
    t(4 downto 1) := "WXYZ";
    assert t = "WXYZ" report "string slice write wrong: " & t severity error;
    -- Function with a dynamic string local (constraint from the formal).
    sv := local_str(slv8);
    assert sv = "10110010" report "dynamic string local wrong: " & sv severity error;
    report "PASS: string object dims and char literals";
    std.env.finish(0);
  end process;
end architecture;
