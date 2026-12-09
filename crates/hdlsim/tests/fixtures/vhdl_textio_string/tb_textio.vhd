-- Probe: textio — readline + integer/string reads and a formatted
-- write are the backbone of many testbenches.
-- Expected: NI=42 NS=hello NR=25 (25 = 5 * 5 written by int write)
library std;
use std.textio.all;

entity tb_textio is
end entity;

architecture sim of tb_textio is
begin
  process
    file f     : text;
    variable l : line;
    variable i : integer;
    variable s : string(1 to 5);
    variable r : integer;
  begin
    file_open(f, "textio_probe.txt", write_mode);
    write(l, string'("42 hello"));
    writeline(f, l);
    write(l, 25);
    writeline(f, l);
    file_close(f);

    file_open(f, "textio_probe.txt", read_mode);
    readline(f, l);
    read(l, i);
    read(l, s);
    report "NI=" & integer'image(i);
    report "NS=" & s;
    readline(f, l);
    read(l, r);
    report "NR=" & integer'image(r);
    file_close(f);
    wait;
  end process;
end architecture;
