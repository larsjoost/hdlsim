library ieee;
use ieee.std_logic_1164.all;
use work.ini_pkg.all;

entity map_synchro is
  port (
    CLK_I      : in  std_logic;
    RSTN_I     : in  std_logic;
    A_val_of_0 : in  std_logic;
    A_val_of_1 : in  std_logic;
    A_val_of_2 : in  std_logic;
    A_val_of_3 : in  std_logic;
    A_val_of_4 : in  std_logic;
    A_val_of_5 : in  std_logic;
    A_SYNC_O   : out ini_t;
    B_val_of_0 : in  std_logic;
    B_val_of_1 : in  std_logic;
    B_val_of_2 : in  std_logic;
    B_val_of_3 : in  std_logic;
    B_val_of_4 : in  std_logic;
    B_val_of_5 : in  std_logic;
    B_SYNC_O   : out ini_t
  );
end entity;

architecture rtl of map_synchro is
begin
  A_SYNC_O.val_of_0 <= A_val_of_0;
  A_SYNC_O.val_of_1 <= A_val_of_1;
  A_SYNC_O.val_of_2 <= A_val_of_2;
  A_SYNC_O.val_of_3 <= A_val_of_3;
  A_SYNC_O.val_of_4 <= A_val_of_4;
  A_SYNC_O.val_of_5 <= A_val_of_5;
  B_SYNC_O.val_of_0 <= B_val_of_0;
  B_SYNC_O.val_of_1 <= B_val_of_1;
  B_SYNC_O.val_of_2 <= B_val_of_2;
  B_SYNC_O.val_of_3 <= B_val_of_3;
  B_SYNC_O.val_of_4 <= B_val_of_4;
  B_SYNC_O.val_of_5 <= B_val_of_5;
end architecture;
