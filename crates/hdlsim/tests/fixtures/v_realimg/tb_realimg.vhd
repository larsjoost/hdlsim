-- Probe: 'image of a real value (LRM 14.1 format).
library ieee;

entity tb_realimg is
end entity;

architecture a of tb_realimg is
begin
  main : process
    variable r : real := 2.5;
  begin
    report "IMG=" & real'image(r);
    report "IMG0=" & real'image(0.5);
    wait;
  end process;
end architecture;
