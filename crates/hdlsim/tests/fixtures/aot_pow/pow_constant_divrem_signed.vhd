use std.env.all;

entity pow_constant_divrem_signed_vhdl is
end entity;

architecture sim of pow_constant_divrem_signed_vhdl is
begin
  main : process
    variable i : integer;
  begin
    i := 4;
    case i is
      when ((- 6) / 3) ** 2 => null;
      when others => assert false report "FAIL pow constant vhdl signed div" severity failure;
    end case;
    i := 1;
    case i is
      when ((- 7) rem 3) ** 2 => null;
      when others => assert false report "FAIL pow constant vhdl signed rem" severity failure;
    end case;
    i := 4;
    case i is
      when ((- 7) mod 3) ** 2 => null;
      when others => assert false report "FAIL pow constant vhdl signed mod" severity failure;
    end case;
    i := 4;
    case i is
      when (7 mod (- 3)) ** 2 => null;
      when others => assert false report "FAIL pow constant vhdl signed mod neg divisor" severity failure;
    end case;
    i := 1;
    case i is
      when (7 rem (- 3)) ** 2 => null;
      when others => assert false report "FAIL pow constant vhdl signed rem neg divisor" severity failure;
    end case;
    report "PASS pow constant divrem signed vhdl";
    finish;
  end process;
end architecture;
