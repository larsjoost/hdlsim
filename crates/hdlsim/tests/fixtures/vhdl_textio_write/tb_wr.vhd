-- Probe: textio WRITE field width, and a TIME write with unit scaling.
-- Line 1: "   42|" then " 7  " (7 in width 3, left-justified)
-- Line 2: a 5 ns time with unit ns prints "5 ns"
use std.textio.all;

entity tb_wr is
end entity;

architecture a of tb_wr is
begin
  main : process
    variable l : line;
  begin
    write(l, 42, field => 6);
    write(l, string'("|"));
    writeline(output, l);
    write(l, 7, field => 3, justified => left);
    writeline(output, l);
    write(l, 5 ns, unit => ns);
    writeline(output, l);
    wait;
  end process;
end architecture;
