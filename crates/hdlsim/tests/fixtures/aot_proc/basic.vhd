use std.env.all;

entity aot_proc_basic is end entity;

architecture tb of aot_proc_basic is
begin
  process
    procedure greet is
    begin
      report "hello from procedure";
    end procedure;
  begin
    greet;
    report "PASS proc basic";
    finish;
  end process;
end architecture;
