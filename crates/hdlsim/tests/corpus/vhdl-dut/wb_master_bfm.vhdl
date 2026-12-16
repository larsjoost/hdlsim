library ieee;
use ieee.std_logic_1164.all;

entity wb_master_bfm is
  generic (
    G_M00_WB_BASEADDR  : std_logic_vector := x"0000_0000";
    G_M00_WB_DATA_WIDTH : natural := 32;
    G_M00_WB_ADDR_WIDTH : natural := 32;
    G_INSTR_FILE       : string := "./prog.txt";
    G_MMREAD_FILE      : string := "./read.txt"
  );
  port (
    WB_CLK_I     : in  std_logic;
    WB_RSTN_I    : in  std_logic;
    M00_WB_ADR_O : out std_logic_vector(G_M00_WB_ADDR_WIDTH-1 downto 0);
    M00_WB_DAT_O : out std_logic_vector(G_M00_WB_DATA_WIDTH-1 downto 0);
    M00_WB_DAT_I : in  std_logic_vector(G_M00_WB_DATA_WIDTH-1 downto 0);
    M00_WB_WE_O  : out std_logic;
    M00_WB_STB_O : out std_logic;
    M00_WB_ACK_I : in  std_logic;
    M00_WB_CYC_O : out std_logic
  );
end entity;

architecture rtl of wb_master_bfm is
begin
  M00_WB_ADR_O <= (others => '0');
  M00_WB_DAT_O <= (others => '0');
  M00_WB_WE_O  <= '0';
  M00_WB_STB_O <= '0';
  M00_WB_CYC_O <= '0';
end architecture;
