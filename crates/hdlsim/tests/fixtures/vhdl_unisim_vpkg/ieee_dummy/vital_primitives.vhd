-- Minimal VITAL_Primitives stub for the Xilinx UNISIM VHDL corpus group
-- (`unisim_VPKG.vhd` does `use IEEE_dummy.VITAL_Primitives.all;`). Only the
-- state-table types VPKG's constants use, mirroring the real VITAL-95 layout.
library ieee_dummy;
use ieee_dummy.vital_timing.all;

package vital_primitives is
  subtype VitalStateSymbolType is VitalTableSymbolType range '/' to 'S';
  type VitalStateTableType is array (natural range <>, natural range <>)
    of VitalStateSymbolType;
end package vital_primitives;
