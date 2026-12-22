use std.env.all;

entity abs_constant_nested is
end entity;

architecture sim of abs_constant_nested is
begin
  main : process
    variable i : integer;
  begin
    i := 8;
    case i is
      when 1 + abs(-7) => null;
      when others => assert false report "FAIL nested constant abs" severity failure;
    end case;
    report "PASS abs constant nested fallback";
    finish;
  end process;
end architecture;
