use std.env.all;

entity abs_real is
end entity;

architecture sim of abs_real is
begin
  main : process
    variable r : real;
  begin
    r := -2.5;
    r := abs r;
    assert r = 2.5 report "FAIL real abs" severity failure;
    report "PASS abs real fallback";
    finish;
  end process;
end architecture;
