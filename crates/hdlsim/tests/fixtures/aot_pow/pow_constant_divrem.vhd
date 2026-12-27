use std.env.all;

entity pow_constant_divrem_vhdl is
end entity;

architecture sim of pow_constant_divrem_vhdl is
begin
  main : process
    variable i : integer;
  begin
    i := 4;
    case i is
      when 2 ** (6 / 3) => null;
      when others => assert false report "FAIL pow constant vhdl div" severity failure;
    end case;
    i := 8;
    case i is
      when 2 ** (7 mod 4) => null;
      when others => assert false report "FAIL pow constant vhdl mod" severity failure;
    end case;
    case i is
      when 2 ** (7 rem 4) => null;
      when others => assert false report "FAIL pow constant vhdl rem" severity failure;
    end case;
    report "PASS pow constant divrem vhdl";
    finish;
  end process;
end architecture;
