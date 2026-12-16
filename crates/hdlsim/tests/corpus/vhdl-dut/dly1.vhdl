entity dly1 is
  port (
    a : in  bit;
    r : out bit
  );
end entity;

architecture rtl of dly1 is
begin
  r <= a;
end architecture;
