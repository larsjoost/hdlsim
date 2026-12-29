use std.env.all;

entity aot_proc_write_uplevel is end entity;

architecture tb of aot_proc_write_uplevel is
begin
  process
    variable gain : integer := 3;
    variable y : integer := 0;
    procedure scale(val : in integer; result : out integer) is
    begin
      gain := 5;
      result := val * gain;
    end procedure;
  begin
    scale(4, y);
    assert y = 20 report "FAIL proc write uplevel y" severity failure;
    assert gain = 5 report "FAIL gain not updated" severity failure;
    report "PASS proc write uplevel";
    finish;
  end process;
end architecture;
