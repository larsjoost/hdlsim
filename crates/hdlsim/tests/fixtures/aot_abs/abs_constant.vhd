use std.env.all;

entity abs_constant is
end entity;

architecture sim of abs_constant is
begin
  main : process
    variable i : integer;
  begin
    i := 7;
    case i is
      when abs(0 - 7) => null;
      when others => assert false report "FAIL ambiguous constant abs" severity failure;
    end case;
    report "PASS abs constant fallback";
    finish;
  end process;
end architecture;
