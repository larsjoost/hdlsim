entity top_test is
  port (
    a  : in  std_logic;
    x1 : out std_logic;
    x2 : out std_logic
  );
end entity;

architecture rtl of top_test is
begin
  x1 <= a;
  x2 <= not a;
end architecture;
