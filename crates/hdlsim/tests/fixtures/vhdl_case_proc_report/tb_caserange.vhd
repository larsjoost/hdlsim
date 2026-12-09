-- Probe: case statement range choices and multiple choice alternatives.
-- Expected: C1=A C2=B C3=C C4=D
entity tb_caserange is
end entity;

architecture sim of tb_caserange is
begin
  process
    procedure check(x : in integer) is
    begin
      case x is
        when 0 =>
          report "C1=A";
        when 1 to 3 =>
          report "C2=B";
        when 4 | 6 =>
          report "C3=C";
        when others =>
          report "C4=D";
      end case;
    end procedure;
  begin
    check(0);
    check(2);
    check(6);
    check(9);
    wait;
  end process;
end architecture;
