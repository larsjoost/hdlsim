use std.env.all;

entity aot_proc_out is end entity;

architecture tb of aot_proc_out is
begin
  process
    variable x : integer := 0;
    procedure set_out(val : in integer; result : out integer) is
    begin
      result := val * 2;
    end procedure;
  begin
    set_out(21, x);
    assert x = 42 report "FAIL proc out" severity failure;
    report "PASS proc out";
    finish;
  end process;
end architecture;
